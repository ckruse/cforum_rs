use std::fmt::Debug;
use std::sync::LazyLock;

use async_trait::async_trait;
use cf_core::CoreError;
use cf_core::validations::{self, FieldErrors};
use jiff_sqlx::{DateTime, ToSqlx};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, PgExecutor, PgPool};
use tokio::time::Instant;

mod authentication;
mod clean_tokens_job;

#[cfg(test)]
mod tests;

pub use authentication::MIN_FAILED_LOGIN_DURATION;
pub use clean_tokens_job::CleanTokensJob;

use crate::groups::{self, Permission};

// DO NOT DERIVE DEBUG! encrypted_password and the tokens should never be in the logs
#[derive(Clone, sqlx::FromRow)]
pub struct User {
    pub user_id: i64,
    pub username: String,
    pub email: Option<String>,
    pub unconfirmed_email: Option<String>,
    pub admin: bool,
    pub active: bool,
    pub encrypted_password: String,
    pub reset_password_token: Option<String>,
    pub reset_password_sent_at: Option<DateTime>,
    pub confirmation_token: Option<String>,
    pub confirmed_at: Option<DateTime>,
    pub confirmation_sent_at: Option<DateTime>,

    pub created_at: DateTime,
    pub updated_at: DateTime,

    pub avatar_file_name: Option<String>,
    pub avatar_content_type: Option<String>,
    pub avatar_file_size: Option<i32>,
    pub avatar_updated_at: Option<DateTime>,

    pub score: i32,
    pub activity: i32,
    pub session_version: i32,

    pub confirmation_captcha: Option<String>,
    pub last_visit: Option<DateTime>,
    pub inactivity_notification_sent_at: Option<DateTime>,
}

impl Debug for User {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("User")
            .field("user_id", &self.user_id)
            .field("username", &self.username)
            .field("email", &self.email)
            .field("unconfirmed_email", &self.unconfirmed_email)
            .field("admin", &self.admin)
            .field("active", &self.active)
            .field("reset_password_sent_at", &self.reset_password_sent_at)
            .field("confirmed_at", &self.confirmed_at)
            .field("confirmation_sent_at", &self.confirmation_sent_at)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("avatar_file_name", &self.avatar_file_name)
            .field("avatar_content_type", &self.avatar_content_type)
            .field("avatar_file_size", &self.avatar_file_size)
            .field("avatar_updated_at", &self.avatar_updated_at)
            .field("score", &self.score)
            .field("activity", &self.activity)
            .field("session_version", &self.session_version)
            .field("last_visit", &self.last_visit)
            .field("inactivity_notification_sent_at", &self.inactivity_notification_sent_at)
            .finish()
    }
}

impl User {
    pub fn is_confirmed(&self) -> bool {
        self.confirmation_sent_at.is_none() || self.confirmed_at.is_some()
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionUser {
    pub user_id: i64,
    pub username: String,
    pub email: Option<String>,
    pub admin: bool,
    pub active: bool,

    pub created_at: DateTime,
    pub updated_at: DateTime,

    pub avatar_file_name: Option<String>,
    pub avatar_content_type: Option<String>,
    pub avatar_file_size: Option<i32>,
    pub avatar_updated_at: Option<DateTime>,

    pub score: i32,
    pub activity: i32,

    pub session_version: i32,
    pub moderator: bool,
    pub unconfirmed: bool,

    #[sqlx(skip)]
    pub permissions: Vec<Permission>,
}

#[async_trait]
pub trait SessionUserTrait {
    fn is_admin(&self) -> bool;
    async fn is_moderator(&self, db: &mut PgConnection) -> Result<bool, CoreError>;
    async fn permissions(&self, db: &mut PgConnection) -> Result<Vec<Permission>, CoreError>;
}

#[async_trait]
impl SessionUserTrait for User {
    fn is_admin(&self) -> bool {
        self.admin
    }

    async fn is_moderator(&self, db: &mut PgConnection) -> Result<bool, CoreError> {
        sqlx::query_scalar!(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM badges_users bu
                JOIN badges b USING(badge_id)
                WHERE bu.user_id = $1 AND bu.active AND b.badge_type = 'moderator_tools'
            ) AS "moderator!"
            "#,
            self.user_id
        )
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
    }

    async fn permissions(&self, db: &mut PgConnection) -> Result<Vec<Permission>, CoreError> {
        groups::permissions_for_user(self.user_id, db).await
    }
}

#[async_trait]
impl SessionUserTrait for SessionUser {
    fn is_admin(&self) -> bool {
        self.admin
    }

    async fn is_moderator(&self, _db: &mut PgConnection) -> Result<bool, CoreError> {
        Ok(self.moderator)
    }

    async fn permissions(&self, _db: &mut PgConnection) -> Result<Vec<Permission>, CoreError> {
        Ok(self.permissions.clone())
    }
}

pub fn init() {
    LazyLock::force(&authentication::DUMMY_HASH);
}

pub async fn find_user_for_login(login: &str, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(
        User,
        r#"
        SELECT * FROM users
        WHERE
            (LOWER(email) = LOWER($1) OR LOWER(username) = LOWER($1))
            AND active = true
        ORDER BY LOWER(email) = LOWER($1) DESC NULLS LAST
        LIMIT 1
        "#,
        login
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn authenticate_user(login: &str, password: &str, db: &PgPool) -> Result<User, CoreError> {
    let deadline = Instant::now() + authentication::MIN_FAILED_LOGIN_DURATION;

    let result = authentication::verify_user(login, password, db).await;

    if result.is_err() {
        tokio::time::sleep_until(deadline).await;
    }

    result
}

pub async fn get_session_user(user_id: i64, db: &PgPool) -> Result<Option<SessionUser>, CoreError> {
    let user: Option<SessionUser> = sqlx::query_as(
        r#"
            SELECT
                *,
                EXISTS(
                    SELECT 1
                    FROM badges_users bu
                    JOIN badges b USING(badge_id)
                    WHERE bu.user_id = u.user_id AND bu.active AND b.badge_type = 'moderator_tools'
                ) AS "moderator",
                (confirmed_at IS NULL AND confirmation_sent_at IS NOT NULL) AS "unconfirmed"
            FROM users u
            WHERE
                user_id = $1
                AND active = true
            "#,
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;

    let Some(mut user) = user else {
        return Ok(None);
    };

    user.permissions = groups::permissions_for_user(user.user_id, db).await?;

    Ok(Some(user))
}

pub struct Info {
    pub user_id: i64,
    pub session_version: i32,
}

pub async fn get_info_by_auth_token(token: &str, db: &PgPool) -> Result<Option<Info>, CoreError> {
    let hashed_token = hash_token(token);

    sqlx::query_as!(
        Info,
        r#"
        SELECT remember_tokens.user_id, session_version
        FROM remember_tokens
        INNER JOIN users USING (user_id)
        WHERE
            users.active = true
            AND token_hash = $1
            AND (
                (replaced_at IS NULL AND expires_at > NOW())
                OR replaced_at > NOW() - interval '60 seconds'
            )
        "#,
        hashed_token
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn generate_token() -> (String, String) {
    let bytes: [u8; 32] = rand::random();
    let token = to_hex(&bytes);
    let hash = hash_token(&token);

    (token, hash)
}

pub fn hash_token(token: &str) -> String {
    to_hex(&Sha256::digest(token.as_bytes()))
}

pub async fn create_auth_token(user_id: i64, expires_at: jiff::Timestamp, db: &PgPool) -> Result<String, CoreError> {
    let (rand_token, hash) = generate_token();

    sqlx::query!(
        r#"
        INSERT INTO remember_tokens (user_id, token_hash, expires_at)
        VALUES ($1, $2, $3)
        "#,
        user_id,
        hash,
        expires_at.to_sqlx()
    )
    .execute(db)
    .await?;

    Ok(rand_token)
}

pub async fn rotate_auth_token(
    old_token: &str,
    expires_at: jiff::Timestamp,
    db: &PgPool,
) -> Result<Option<String>, CoreError> {
    let mut tx = db.begin().await?;

    let user_id = sqlx::query_scalar!(
        r#"
        UPDATE remember_tokens
        SET replaced_at = NOW()
        WHERE
            token_hash = $1
            AND replaced_at IS NULL
            AND expires_at > NOW()
        RETURNING user_id
        "#,
        hash_token(old_token)
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(user_id) = user_id else {
        // token is already rotated, don't do anything
        return Ok(None);
    };

    let (new_token, hash) = generate_token();

    sqlx::query!(
        r#"
        INSERT INTO remember_tokens (user_id, token_hash, expires_at)
        VALUES ($1, $2, $3)
        "#,
        user_id,
        hash,
        expires_at.to_sqlx()
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Some(new_token))
}

pub async fn reset_auth_token(token: &str, db: &PgPool) -> Result<(), CoreError> {
    let hash = hash_token(token);

    sqlx::query!("DELETE FROM remember_tokens WHERE token_hash = $1", hash)
        .execute(db)
        .await?;

    Ok(())
}

pub async fn delete_all_tokens(user_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM remember_tokens WHERE user_id = $1", user_id)
        .execute(db)
        .await?;

    Ok(())
}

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
        "#,
        hashed_token
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_active_user(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(User, "SELECT * FROM users WHERE user_id = $1 AND active", user_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}
