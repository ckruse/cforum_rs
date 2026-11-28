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
use cf_domains::accounts::{self, MIN_FAILED_LOGIN_DURATION};
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn authenticates_user_with_argon2_hash(db: PgPool) {
    let user = UserBuilder::new().username("luke").password("secret").create(&db).await;

    assert!(user.encrypted_password.starts_with("$argon2"));

    let result = accounts::authenticate_user(&user.username, "secret", &db)
        .await
        .expect("authenticate_user should succeed");

    assert_eq!(user.user_id, result.user_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn authenticates_user_with_bcrypt_hash(db: PgPool) {
    let hash = bcrypt::hash("secret", 4).unwrap();
    assert!(hash.starts_with("$2b$"));

    let user = UserBuilder::new()
        .username("luke")
        .encrypted_password(hash)
        .create(&db)
        .await;

    let result = accounts::authenticate_user(&user.username, "secret", &db)
        .await
        .expect("authenticate_user should succeed");

    assert_eq!(user.user_id, result.user_id);

    let stored_hash: String = sqlx::query_scalar("SELECT encrypted_password FROM users WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_one(&db)
        .await
        .unwrap();

    assert!(stored_hash.starts_with("$argon2"));

    accounts::authenticate_user(&user.username, "secret", &db)
        .await
        .expect("authenticate_user should succeed");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn returns_auth_failed_for_invalid_password(db: PgPool) {
    let user = UserBuilder::new().username("luke").password("secret").create(&db).await;

    let result = accounts::authenticate_user(&user.username, "invalid", &db).await;

    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn returns_auth_failed_for_unknown_user(db: PgPool) {
    let result = accounts::authenticate_user("unknown", "invalid", &db).await;
    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn returns_auth_failed_for_empty_hash(db: PgPool) {
    let user = UserBuilder::new().username("luke").create(&db).await;

    let result = accounts::authenticate_user(&user.username, "invalid", &db).await;

    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn returns_auth_failed_for_invalid_hash(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .encrypted_password("invalid")
        .create(&db)
        .await;

    let result = accounts::authenticate_user(&user.username, "invalid", &db).await;

    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn returns_auth_failed_for_inactive_user(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .active(false)
        .create(&db)
        .await;

    let result = accounts::authenticate_user(&user.username, "secret", &db).await;

    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn returns_auth_failed_for_user_in_deletion(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .in_deletion(true)
        .create(&db)
        .await;

    let result = accounts::authenticate_user(&user.username, "secret", &db).await;

    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn authenticates_user_by_email_case_insensitively(db: PgPool) {
    let user = UserBuilder::new()
        .email("luke@example.org")
        .password("secret")
        .create(&db)
        .await;

    let result = accounts::authenticate_user("LUKE@example.org", "secret", &db)
        .await
        .expect("authenticate_user should succeed");

    assert_eq!(user.user_id, result.user_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn failed_login_takes_at_least_the_minimum_duration(db: PgPool) {
    let started = std::time::Instant::now();

    let result = accounts::authenticate_user("unknown", "invalid", &db).await;

    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
    assert!(started.elapsed() >= MIN_FAILED_LOGIN_DURATION);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn prefers_email_match_over_username_match(db: PgPool) {
    // created first on purpose!
    UserBuilder::new()
        .username("luke@example.org")
        .password("username-secret")
        .create(&db)
        .await;

    let email_user = UserBuilder::new()
        .username("luke")
        .email("luke@example.org")
        .password("email-secret")
        .create(&db)
        .await;

    let result = accounts::authenticate_user("luke@example.org", "email-secret", &db)
        .await
        .expect("authenticate_user should succeed");

    assert_eq!(email_user.user_id, result.user_id);

    let result = accounts::authenticate_user("luke@example.org", "username-secret", &db).await;

    assert!(matches!(result, Err(CoreError::AuthenticationFailed)));
}
