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

use std::sync::LazyLock;
use std::time::Duration;

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use cf_core::CoreError;
use sqlx::{PgExecutor, PgPool};
use tokio::sync::Semaphore;
use tokio::time::Instant;

use super::User;

pub const MIN_FAILED_LOGIN_DURATION: Duration = Duration::from_millis(500);
static MAX_PARALLEL_HASHING: Semaphore = Semaphore::const_new(4);

static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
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

pub(super) async fn hash_password(password: &str) -> Result<String, CoreError> {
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

pub(super) async fn password_matches(user: &User, password: &str) -> bool {
    if !user.has_password() {
        let _ = check_password(password, &DUMMY_HASH).await;
        return false;
    }

    match check_password(password, &user.encrypted_password).await {
        Ok(is_correct) => is_correct,
        Err(e) => {
            tracing::error!(user_id = user.user_id, error = %e, "could not verify password hash");
            let _ = check_password(password, &DUMMY_HASH).await;
            false
        }
    }
}

async fn verify_user(user: Option<User>, password: &str, db: &PgPool) -> Result<User, CoreError> {
    let Some(user) = user else {
        let _ = check_password(password, &DUMMY_HASH).await;
        return Err(CoreError::AuthenticationFailed);
    };

    if !password_matches(&user, password).await {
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

pub fn init() {
    LazyLock::force(&DUMMY_HASH);
}

pub async fn find_user_for_login(login: &str, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(
        User,
        r#"
        SELECT * FROM users
        WHERE
            (LOWER(email) = LOWER($1) OR LOWER(username) = LOWER($1))
            AND active = true
            AND NOT in_deletion
        ORDER BY LOWER(email) = LOWER($1) DESC NULLS LAST
        LIMIT 1
        "#,
        login
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn authenticate_loaded_user(user: Option<User>, password: &str, db: &PgPool) -> Result<User, CoreError> {
    let deadline = Instant::now() + MIN_FAILED_LOGIN_DURATION;

    let result = verify_user(user, password, db).await;

    if result.is_err() {
        tokio::time::sleep_until(deadline).await;
    }

    result
}

#[tracing::instrument(name = "accounts.authenticate_user", skip_all)]
pub async fn authenticate_user(login: &str, password: &str, db: &PgPool) -> Result<User, CoreError> {
    let user = find_user_for_login(login, db).await?;
    authenticate_loaded_user(user, password, db).await
}
