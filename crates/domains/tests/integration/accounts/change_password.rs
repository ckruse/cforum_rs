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

use std::time::Instant;

use cf_core::CoreError;
use cf_domains::accounts;
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn change_data(old_password: &str, password: &str, password_confirmation: &str) -> accounts::PasswordChange {
    accounts::PasswordChange {
        old_password: old_password.to_owned(),
        password: password.to_owned(),
        password_confirmation: password_confirmation.to_owned(),
    }
}

async fn change(user_id: i64, data: accounts::PasswordChange, db: &PgPool) -> Result<Option<i32>, CoreError> {
    accounts::change_password(user_id, &data, db)
        .await
        .map(|changed| changed.map(|(session_version, _)| session_version))
}

fn validation_errors(result: Result<Option<i32>, CoreError>) -> cf_core::validations::FieldErrors {
    match result {
        Err(CoreError::Validation(errors)) => errors,
        other => panic!("expected validation error, got {other:?}"),
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn change_password_changes_password_and_invalidates_sessions(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .password("old-secret")
        .create(&db)
        .await;
    let auth_token = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    accounts::create_password_reset_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    let version = change(user.user_id, change_data("old-secret", "new-long-secret", "new-long-secret"), &db)
        .await
        .unwrap();

    let updated = accounts::get_active_user(user.user_id, &db).await.unwrap().unwrap();
    assert_eq!(Some(user.session_version + 1), version);
    assert_eq!(user.session_version + 1, updated.session_version);
    assert!(updated.reset_password_token.is_none());
    assert!(updated.reset_password_sent_at.is_none());

    assert!(
        accounts::renew_auth_token(&auth_token, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_none()
    );

    accounts::authenticate_user("luke", "new-long-secret", &db)
        .await
        .expect("new password should work");
    assert!(accounts::authenticate_user("luke", "old-secret", &db).await.is_err());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn wrong_old_password_is_rejected_slowly(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .password("old-secret")
        .create(&db)
        .await;

    let start = Instant::now();
    let result = change(user.user_id, change_data("wrong-secret", "new-long-secret", "new-long-secret"), &db).await;
    let elapsed = start.elapsed();

    let errors = validation_errors(result);
    assert_eq!(vec!["Das aktuelle Passwort ist falsch!"], errors.get("old_password"));
    assert!(elapsed >= accounts::MIN_FAILED_LOGIN_DURATION, "took only {elapsed:?}");

    let updated = accounts::get_active_user(user.user_id, &db).await.unwrap().unwrap();
    assert_eq!(user.session_version, updated.session_version);
    assert!(accounts::authenticate_user("luke", "old-secret", &db).await.is_ok());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_new_password_is_rejected_before_checking_old_password(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .password("old-secret")
        .create(&db)
        .await;

    let errors =
        validation_errors(change(user.user_id, change_data("wrong-secret", "elevenchars", "elevenchars"), &db).await);

    assert!(!errors.get("password").is_empty());
    assert!(errors.get("old_password").is_empty());
    assert!(accounts::authenticate_user("luke", "old-secret", &db).await.is_ok());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_without_password_cannot_change_it(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    let errors = validation_errors(
        change(user.user_id, change_data("anything", "new-long-secret", "new-long-secret"), &db).await,
    );

    assert_eq!(vec!["Das aktuelle Passwort ist falsch!"], errors.get("old_password"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn inactive_users_cannot_change_password(db: PgPool) {
    let inactive = UserBuilder::new()
        .password("old-secret")
        .active(false)
        .create(&db)
        .await;
    let deleted = UserBuilder::new()
        .username("leia")
        .email("leia@example.org")
        .password("old-secret")
        .in_deletion(true)
        .create(&db)
        .await;

    for user in [inactive, deleted] {
        let result = change(user.user_id, change_data("old-secret", "new-long-secret", "new-long-secret"), &db)
            .await
            .unwrap();

        assert_eq!(None, result);
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn broken_password_hash_is_treated_as_wrong_password(db: PgPool) {
    let user = UserBuilder::new().password("old-secret").create(&db).await;

    sqlx::query("UPDATE users SET encrypted_password = 'broken-hash' WHERE user_id = $1")
        .bind(user.user_id)
        .execute(&db)
        .await
        .unwrap();

    let errors = validation_errors(
        change(user.user_id, change_data("old-secret", "new-long-secret", "new-long-secret"), &db).await,
    );

    assert_eq!(vec!["Das aktuelle Passwort ist falsch!"], errors.get("old_password"));

    let updated = accounts::get_active_user(user.user_id, &db).await.unwrap().unwrap();
    assert_eq!("broken-hash", updated.encrypted_password);
    assert_eq!(user.session_version, updated.session_version);
}
