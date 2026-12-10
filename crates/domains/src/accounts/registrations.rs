/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use cf_core::CoreError;
use cf_core::text::normalize_name;
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use sqlx::{Acquire, PgConnection, PgExecutor, PgPool, Postgres};

use super::{
    ResendUserConfirmationMailerJob, User, UserConfirmationMailerJob, authentication, generate_token, hash_token,
    validate_password,
};
use crate::auditing::{self, Act};

mod cleanup_unconfirmed_users_job;

pub use cleanup_unconfirmed_users_job::CleanupUnconfirmedUsersJob;

#[derive(Debug, Clone)]
pub struct RegistrationData {
    pub username: String,
    pub email: String,
    pub password: String,
    pub password_confirmation: String,
}

async fn username_taken(username: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
          SELECT user_id
          FROM users
          WHERE LOWER(username) = LOWER($1) AND user_id IS DISTINCT FROM $2
        ) AS "result!"
        "#,
        username,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub(crate) async fn validate_username(
    errors: &mut FieldErrors,
    username: &str,
    nick_denylist: &[String],
    current: Option<&User>,
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    let username = normalize_name(username);
    let username = username.as_str();

    if current.is_some_and(|user| user.username == username) {
        return Ok(());
    }

    validations::required(errors, "username", Some(username), "Bitte geben Sie einen Benutzernamen an!");

    validations::min_length(
        errors,
        "username",
        Some(username),
        3,
        "Der Benutzername muss mindestens 3 Zeichen lang sein!",
    );

    validations::max_length(
        errors,
        "username",
        Some(username),
        60,
        "Der Benutzername darf höchstens 60 Zeichen lang sein!",
    );

    validations::denylist(errors, "username", Some(username), nick_denylist, "Dieser Benutzername ist nicht erlaubt!");

    if username_taken(username, current.map(|user| user.user_id), db).await? {
        errors.add("username", "Der Benutzername ist bereits vergeben!");
    }

    Ok(())
}

pub(crate) fn validate_email(errors: &mut FieldErrors, field: &str, email: &str) {
    validations::required(errors, field, Some(email), "Bitte geben Sie eine E-Mail-Adresse an!");
    validations::email_format(errors, field, Some(email), "Bitte geben Sie eine gültige E-Mail-Adresse an!");
    validations::max_length(
        errors,
        field,
        Some(email),
        255,
        "Die E-Mail-Adresse darf höchstens 255 Zeichen lang sein!",
    );
}

pub async fn validate_registration(
    data: &RegistrationData,
    nick_denylist: &[String],
    db: &mut PgConnection,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    validate_username(&mut errors, &data.username, nick_denylist, None, &mut *db).await?;
    validate_email(&mut errors, "email", &data.email);

    validate_password(&mut errors, &data.password, &data.password_confirmation);

    Ok(errors)
}

#[derive(Debug)]
pub enum Create {
    Created(Box<User>),
    EmailTaken,
}

pub async fn create_user(data: &RegistrationData, nick_denylist: &[String], db: &PgPool) -> Result<Create, CoreError> {
    validate_registration(data, nick_denylist, &mut *db.acquire().await?)
        .await?
        .into_result()?;

    let password = authentication::hash_password(&data.password).await?;
    let mut tx = db.begin().await?;

    let result = sqlx::query_as!(
        User,
        r#"
        INSERT INTO users (username, email, encrypted_password, created_at, updated_at)
        VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        normalize_name(&data.username),
        data.email,
        password
    )
    .fetch_one(&mut *tx)
    .await;

    match result {
        Ok(user) => {
            auditing::audit(&user, Act::Create, None, &mut tx).await?;

            let job = UserConfirmationMailerJob { user_id: user.user_id };
            cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;

            tx.commit().await?;

            Ok(Create::Created(Box::new(user)))
        }

        Err(sqlx::Error::Database(err)) if err.is_unique_violation() => match err.constraint() {
            Some("users_username_idx") => {
                let mut errors = FieldErrors::new();
                errors.add("username", "Der Benutzername ist bereits vergeben!");
                Err(CoreError::Validation(errors))
            }

            Some("users_email_idx") => {
                tx.rollback().await?;
                resend_confirmation(&data.email, true, &mut *db.acquire().await?).await?;

                Ok(Create::EmailTaken)
            }

            _ => Err(sqlx::Error::Database(err).into()),
        },

        Err(e) => Err(e.into()),
    }
}

pub async fn resend_confirmation(email: &str, rogue: bool, db: &mut PgConnection) -> Result<(), CoreError> {
    let job = ResendUserConfirmationMailerJob {
        email: email.to_owned(),
        rogue,
    };

    cf_jobs::enqueue(job, EnqueueOpts::default(), db).await?;

    Ok(())
}

pub async fn confirm_user(token: &str, db: impl Acquire<'_, Database = Postgres>) -> Result<Option<User>, CoreError> {
    let token = hash_token(token);
    let mut tx = db.begin().await?;

    let user = sqlx::query_as!(
        User,
        r#"
        UPDATE users
        SET
            confirmed_at = NOW() AT TIME ZONE 'utc',
            confirmation_token = NULL
        WHERE
            confirmation_sent_at > NOW() AT TIME ZONE 'utc' - interval '24 hours'
            AND confirmed_at IS NULL
            AND active = true
            AND NOT in_deletion
            AND confirmation_token = $1
        RETURNING *
        "#,
        token
    )
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(user) = &user {
        auditing::audit(user, Act::Confirm, Some(user.user_id), &mut tx).await?;
    }

    tx.commit().await?;

    Ok(user)
}

pub async fn rate_limit_confirmation_mail(user_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    let rslt = sqlx::query!(
        r#"
        UPDATE users
        SET
            confirmation_sent_at = NOW() AT TIME ZONE 'utc',
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_id = $1
            AND active = true
            AND NOT in_deletion
            AND (confirmation_sent_at IS NULL
                 OR confirmation_sent_at <= NOW() AT TIME ZONE 'utc' - interval '10 minutes')
        "#,
        user_id
    )
    .execute(db)
    .await?;

    Ok(rslt.rows_affected() > 0)
}

pub async fn create_confirmation_token(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<String>, CoreError> {
    let (token, hashed) = generate_token();

    let rslt = sqlx::query!(
        r#"
        UPDATE users
        SET
            confirmation_token = $1,
            confirmation_sent_at = NOW() AT TIME ZONE 'utc',
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_id = $2
            AND active = true
            AND NOT in_deletion
            AND confirmed_at IS NULL
        "#,
        hashed,
        user_id
    )
    .execute(db)
    .await?;

    if rslt.rows_affected() > 0 {
        Ok(Some(token))
    } else {
        Ok(None)
    }
}
