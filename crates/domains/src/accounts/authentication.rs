use std::sync::LazyLock;
use std::time::Duration;

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use cf_core::CoreError;
use sqlx::PgPool;
use tokio::sync::Semaphore;

use super::User;

pub const MIN_FAILED_LOGIN_DURATION: Duration = Duration::from_millis(500);
static MAX_PARALLEL_HASHING: Semaphore = Semaphore::const_new(4);

pub static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    Argon2::default()
        .hash_password(b"dummy-password")
        .expect("failed to create dummy password hash")
        .to_string()
});

async fn limit_hashing<T, F>(work: F) -> Result<T, CoreError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let permit = MAX_PARALLEL_HASHING
        .acquire()
        .await
        .map_err(|e| CoreError::General(e.to_string()))?;

    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .map_err(|e| CoreError::General(e.to_string()))
}

async fn check_password(password: &str, hash: &str) -> Result<bool, CoreError> {
    let password = password.to_owned();
    let hash = hash.to_owned();

    limit_hashing(move || {
        if !hash.starts_with("$argon2") {
            return bcrypt::verify(&password, &hash).map_err(|e| CoreError::General(e.to_string()));
        }

        match Argon2::default().verify_password(password.as_bytes(), hash.as_str()) {
            Ok(()) => Ok(true),
            Err(argon2::password_hash::Error::PasswordInvalid) => Ok(false),
            Err(e) => Err(CoreError::General(e.to_string())),
        }
    })
    .await
    .map_err(|e| CoreError::General(e.to_string()))?
}

pub async fn hash_password(password: &str) -> Result<String, CoreError> {
    let password = password.to_owned();

    limit_hashing(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|hash| hash.to_string())
            .map_err(|e| CoreError::General(e.to_string()))
    })
    .await
    .map_err(|e| CoreError::General(e.to_string()))?
}

pub async fn verify_user(login: &str, password: &str, db: &PgPool) -> Result<User, CoreError> {
    let user = super::find_user_for_login(login, db)
        .await?
        .filter(|user| !user.encrypted_password.is_empty());

    let Some(user) = user else {
        let _ = check_password(password, &DUMMY_HASH).await;
        return Err(CoreError::AuthenticationFailed);
    };

    let is_correct = match check_password(password, &user.encrypted_password).await {
        Ok(is_correct) => is_correct,
        Err(e) => {
            tracing::error!(user_id = user.user_id, error = %e, "could not verify password hash");
            let _ = check_password(password, &DUMMY_HASH).await;
            false
        }
    };

    if !is_correct {
        return Err(CoreError::AuthenticationFailed);
    }

    if !user.encrypted_password.starts_with("$argon2") {
        let updated_password = hash_password(password).await?;

        sqlx::query!("UPDATE users SET encrypted_password = $1 WHERE user_id = $2", updated_password, user.user_id)
            .execute(db)
            .await?;
    }

    Ok(user)
}
