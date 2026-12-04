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
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection, PgExecutor, PgPool};
use tokio::time::Instant;

use super::{
    ResetPasswordMailerJob, User, authentication, delete_all_tokens, generate_token, get_active_user, hash_token,
};
use crate::effects::Effects;
use crate::live::Affected;

#[cfg(test)]
mod tests;

pub async fn create_password_reset_token(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<String>, CoreError> {
    let (token, hashed) = generate_token();

    let rslt = sqlx::query!(
        r#"
        UPDATE users
        SET
            reset_password_token = $1,
            reset_password_sent_at = NOW() AT TIME ZONE 'utc',
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_id = $2
            AND active = true
            AND NOT in_deletion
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

pub async fn mark_password_reset_requested(user_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    let rslt = sqlx::query!(
        r#"
        UPDATE users
        SET
            reset_password_token = NULL,
            reset_password_sent_at = NOW() AT TIME ZONE 'utc',
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_id = $1
            AND active = true
            AND NOT in_deletion
            AND (reset_password_sent_at IS NULL OR reset_password_sent_at < NOW() AT TIME ZONE 'utc' - interval '5 minutes')
        "#,
        user_id
    )
    .execute(db)
    .await?;

    Ok(rslt.rows_affected() > 0)
}

pub async fn request_password_reset(user_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;

    if mark_password_reset_requested(user_id, &mut *tx).await? {
        cf_jobs::enqueue(ResetPasswordMailerJob { user_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    Ok(())
}

#[derive(Clone, Debug)]
pub struct PasswordReset {
    pub token: String,
    pub password: String,
    pub password_confirmation: String,
}

pub fn validate_password_reset(data: &PasswordReset) -> FieldErrors {
    let mut errors = FieldErrors::new();
    validate_password(&mut errors, &data.password, &data.password_confirmation);
    errors
}

pub fn validate_password(errors: &mut FieldErrors, password: &str, password_confirmation: &str) {
    validations::required(errors, "password", Some(password), "Bitte geben Sie ein Passwort an!");

    validations::confirmation(
        errors,
        "password_confirmation",
        Some(password),
        Some(password_confirmation),
        "Das Passwort und die Passwort-Bestätigung stimmen nicht überein!",
    );

    validations::min_length(
        errors,
        "password",
        Some(password),
        12,
        "Das Passwort muss mindestens 12 Zeichen lang sein!",
    );
}

pub async fn reset_password(data: &PasswordReset, db: &mut PgConnection) -> Result<Option<Effects>, CoreError> {
    validate_password_reset(data).into_result()?;

    let hashed_token = hash_token(&data.token);

    let user_id: Option<i64> = sqlx::query_scalar!(
        r#"
        SELECT user_id
        FROM users
        WHERE
            reset_password_token = $1
            AND reset_password_sent_at + interval '24 hours' > NOW() AT TIME ZONE 'utc'
            AND active = true
            AND NOT in_deletion
        "#,
        hashed_token
    )
    .fetch_optional(&mut *db)
    .await?;

    if user_id.is_none() {
        return Ok(None);
    };

    let hashed_password = authentication::hash_password(&data.password).await?;

    let mut tx = db.begin().await?;

    let user_id = sqlx::query_scalar!(
        r#"
        UPDATE users
        SET
            encrypted_password = $1,
            session_version = session_version + 1,
            reset_password_token = NULL,
            reset_password_sent_at = NULL,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            reset_password_token = $2
            AND reset_password_sent_at + interval '24 hours' > NOW() AT TIME ZONE 'utc'
            AND active = true
            AND NOT in_deletion
        RETURNING user_id
        "#,
        hashed_password,
        hashed_token
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(user_id) = user_id else {
        return Ok(None);
    };

    delete_all_tokens(user_id, &mut *tx).await?;

    tx.commit().await?;

    Ok(Some(Effects::new().access_changed(Affected::Users(vec![user_id]))))
}

pub async fn get_user_by_reset_password_token(token: &str, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    let hashed_token = hash_token(token);

    sqlx::query_as!(
        User,
        r#"
        SELECT *
        FROM users
        WHERE
            reset_password_token = $1
            AND reset_password_sent_at + interval '24 hours' > NOW() AT TIME ZONE 'utc'
            AND active = true
            AND NOT in_deletion
        "#,
        hashed_token
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

#[derive(Debug)]
pub struct PasswordChange {
    pub old_password: String,
    pub password: String,
    pub password_confirmation: String,
}

pub fn validate_password_change(data: &PasswordChange) -> FieldErrors {
    let mut errors = FieldErrors::new();

    validations::required(
        &mut errors,
        "old_password",
        Some(&data.old_password),
        "Bitte geben Sie Ihr aktuelles Passwort an!",
    );
    validate_password(&mut errors, &data.password, &data.password_confirmation);

    errors
}

pub async fn change_password(
    user_id: i64,
    data: &PasswordChange,
    db: &PgPool,
) -> Result<Option<(i32, Effects)>, CoreError> {
    validate_password_change(data).into_result()?;

    let deadline = Instant::now() + authentication::MIN_FAILED_LOGIN_DURATION;

    let Some(user) = get_active_user(user_id, db).await? else {
        return Ok(None);
    };

    let is_correct = if user.encrypted_password.is_empty() {
        let _ = authentication::check_password(&data.old_password, &authentication::DUMMY_HASH).await;
        false
    } else {
        match authentication::check_password(&data.old_password, &user.encrypted_password).await {
            Ok(is_correct) => is_correct,
            Err(e) => {
                tracing::error!(user_id, error = %e, "could not verify password hash");
                false
            }
        }
    };

    if !is_correct {
        tokio::time::sleep_until(deadline).await;

        let mut errors = FieldErrors::new();
        errors.add("old_password", "Das aktuelle Passwort ist falsch!");
        return Err(CoreError::Validation(errors));
    }

    let hashed_password = authentication::hash_password(&data.password).await?;

    let mut tx = db.begin().await?;

    let session_version = sqlx::query_scalar!(
        r#"
        UPDATE users
        SET
            encrypted_password = $1,
            session_version = session_version + 1,
            reset_password_token = NULL,
            reset_password_sent_at = NULL,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE
            user_id = $2
            AND encrypted_password = $3
            AND active = true
            AND NOT in_deletion
        RETURNING session_version
        "#,
        hashed_password,
        user_id,
        user.encrypted_password
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(session_version) = session_version else {
        return Ok(None);
    };

    delete_all_tokens(user_id, &mut *tx).await?;

    tx.commit().await?;

    let effects = Effects::new().access_changed(Affected::Users(vec![user_id]));

    Ok(Some((session_version, effects)))
}
