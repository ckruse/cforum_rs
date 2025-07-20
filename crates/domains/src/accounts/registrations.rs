use cf_core::CoreError;
use cf_core::validations::{self, FieldErrors};
use sqlx::{Acquire, PgConnection, PgExecutor, Postgres};

use super::{User, authentication, generate_token, hash_token, validate_password};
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

async fn username_taken(username: &str, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
          SELECT user_id
          FROM users
          WHERE LOWER(username) = LOWER($1)
        ) AS "result!"
        "#,
        username
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn validate_registration(
    data: &RegistrationData,
    nick_denylist: &[String],
    db: &mut PgConnection,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    validations::required(&mut errors, "username", Some(&data.username), "Bitte geben Sie einen Benutzernamen an!");

    validations::min_length(
        &mut errors,
        "username",
        Some(&data.username),
        3,
        "Der Benutzername muss mindestens 3 Zeichen lang sein!",
    );

    validations::max_length(
        &mut errors,
        "username",
        Some(&data.username),
        60,
        "Der Benutzername darf höchstens 60 Zeichen lang sein!",
    );

    validations::denylist(
        &mut errors,
        "username",
        Some(&data.username),
        nick_denylist,
        "Dieser Benutzername ist nicht erlaubt!",
    );

    if username_taken(&data.username, &mut *db).await? {
        errors.add("username", "Der Benutzername ist bereits vergeben!");
    }

    validations::required(&mut errors, "email", Some(&data.email), "Bitte geben Sie eine Email-Adresse an!");
    validations::email_format(
        &mut errors,
        "email",
        Some(&data.email),
        "Bitte geben Sie eine gültige Email-Adresse an!",
    );

    validations::max_length(
        &mut errors,
        "email",
        Some(&data.email),
        255,
        "Die Email-Adresse darf höchstens 255 Zeichen lang sein!",
    );

    validate_password(&mut errors, &data.password, &data.password_confirmation);

    Ok(errors)
}

#[derive(Debug)]
#[expect(clippy::large_enum_variant, reason = "short-lived return value")]
pub enum Create {
    Created(User),
    EmailTaken,
}

pub async fn create_user(
    data: &RegistrationData,
    nick_denylist: &[String],
    db: &mut PgConnection,
) -> Result<Create, CoreError> {
    let mut tx = db.begin().await?;

    validate_registration(data, nick_denylist, &mut tx)
        .await?
        .into_result()?;
    let password = authentication::hash_password(&data.password).await?;

    let result = sqlx::query_as!(
        User,
        r#"
        INSERT INTO users (username, email, encrypted_password, created_at, updated_at)
        VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        data.username,
        data.email,
        password
    )
    .fetch_one(&mut *tx)
    .await;

    match result {
        Ok(user) => {
            auditing::audit(&user, Act::Create, None, &mut tx).await?;
            tx.commit().await?;
            Ok(Create::Created(user))
        }

        Err(sqlx::Error::Database(err)) if err.is_unique_violation() => match err.constraint() {
            Some("users_username_idx") => {
                let mut errors = FieldErrors::new();
                errors.add("username", "Der Benutzername ist bereits vergeben!");
                Err(CoreError::Validation(errors))
            }

            Some("users_email_idx") => Ok(Create::EmailTaken),
            _ => Err(sqlx::Error::Database(err).into()),
        },

        Err(e) => Err(e.into()),
    }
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
