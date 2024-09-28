use cf_core::CoreError;
use cf_core::validations::{self, FieldErrors};
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{User, authentication, delete_all_tokens, generate_token, hash_token};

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
            AND (reset_password_sent_at IS NULL OR reset_password_sent_at < NOW() AT TIME ZONE 'utc' - interval '5 minutes')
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

pub async fn reset_password(data: &PasswordReset, db: &mut PgConnection) -> Result<bool, CoreError> {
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
        return Ok(false);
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
        return Ok(false);
    };

    delete_all_tokens(user_id, &mut *tx).await?;

    tx.commit().await?;

    Ok(true)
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
