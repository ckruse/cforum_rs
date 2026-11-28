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
use cf_domains::accounts;
use cf_domains::effects::Effects;
use cf_domains::live::Affected;
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn reset_data(token: &str, password: &str) -> accounts::PasswordReset {
    accounts::PasswordReset {
        token: token.to_owned(),
        password: password.to_owned(),
        password_confirmation: password.to_owned(),
    }
}

async fn backdate_reset_token(user_id: i64, interval: &str, db: &PgPool) {
    sqlx::query("UPDATE users SET reset_password_sent_at = reset_password_sent_at - $2::interval WHERE user_id = $1")
        .bind(user_id)
        .bind(interval)
        .execute(db)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn password_reset_token_is_rate_limited(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    assert!(
        accounts::create_password_reset_token(user.user_id, &db)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        accounts::create_password_reset_token(user.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );

    backdate_reset_token(user.user_id, "6 minutes", &db).await;

    assert!(
        accounts::create_password_reset_token(user.user_id, &db)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn no_password_reset_token_for_inactive_user(db: PgPool) {
    let user = UserBuilder::new().active(false).create(&db).await;
    assert!(
        accounts::create_password_reset_token(user.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn finds_user_by_valid_reset_token(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let token = accounts::create_password_reset_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    let found = accounts::get_user_by_reset_password_token(&token, &db)
        .await
        .unwrap()
        .expect("should find user");
    assert_eq!(user.user_id, found.user_id);
    assert_eq!(Some(accounts::hash_token(&token)), found.reset_password_token);

    assert!(
        accounts::get_user_by_reset_password_token("wrong", &db)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_token_expires_after_24_hours(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let token = accounts::create_password_reset_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    backdate_reset_token(user.user_id, "24 hours 1 minute", &db).await;

    assert!(
        accounts::get_user_by_reset_password_token(&token, &db)
            .await
            .unwrap()
            .is_none()
    );

    let mut conn = db.acquire().await.unwrap();
    assert!(
        accounts::reset_password(&reset_data(&token, "new-long-secret"), &mut conn)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_password_changes_password_and_invalidates_sessions(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .password("old-secret")
        .create(&db)
        .await;
    let auth_token = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    let token = accounts::create_password_reset_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    let mut conn = db.acquire().await.unwrap();
    let effects = accounts::reset_password(&reset_data(&token, "new-long-secret"), &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, Some(Effects::new().access_changed(Affected::Users(vec![user.user_id]))));
    drop(conn);

    let updated = accounts::get_active_user(user.user_id, &db).await.unwrap().unwrap();
    assert_eq!(user.session_version + 1, updated.session_version);
    assert!(updated.reset_password_token.is_none());
    assert!(updated.reset_password_sent_at.is_none());

    assert_eq!(0, super::token_count(user.user_id, &db).await);
    assert!(
        accounts::get_info_by_auth_token(&auth_token, &db)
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
async fn reset_token_can_only_be_used_once(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let token = accounts::create_password_reset_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    let mut conn = db.acquire().await.unwrap();
    assert!(
        accounts::reset_password(&reset_data(&token, "first-long-secret"), &mut conn)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        accounts::reset_password(&reset_data(&token, "second-long-secret"), &mut conn)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn inactive_user_cannot_use_reset_token(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let token = accounts::create_password_reset_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    sqlx::query("UPDATE users SET active = false WHERE user_id = $1")
        .bind(user.user_id)
        .execute(&db)
        .await
        .unwrap();

    assert!(
        accounts::get_user_by_reset_password_token(&token, &db)
            .await
            .unwrap()
            .is_none()
    );

    let mut conn = db.acquire().await.unwrap();
    assert!(
        accounts::reset_password(&reset_data(&token, "new-long-secret"), &mut conn)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_password_rejects_invalid_password_and_keeps_token(db: PgPool) {
    let user = UserBuilder::new()
        .username("luke")
        .password("old-secret")
        .create(&db)
        .await;
    let token = accounts::create_password_reset_token(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();

    let mut conn = db.acquire().await.unwrap();

    let result = accounts::reset_password(&reset_data(&token, "kurz"), &mut conn).await;
    let Err(CoreError::Validation(errors)) = result else {
        panic!("expected validation error, got {result:?}");
    };
    assert!(!errors.get("password").is_empty());

    let mut mismatch = reset_data(&token, "new-long-secret");
    mismatch.password_confirmation = "other-long-secret".to_owned();
    let result = accounts::reset_password(&mismatch, &mut conn).await;
    let Err(CoreError::Validation(errors)) = result else {
        panic!("expected validation error for mismatch, got {result:?}");
    };
    assert!(!errors.get("password_confirmation").is_empty());

    drop(conn);

    accounts::authenticate_user("luke", "old-secret", &db)
        .await
        .expect("old password should still work");
    assert!(
        accounts::get_user_by_reset_password_token(&token, &db)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn request_password_reset_enqueues_mailer_once_per_window(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    accounts::request_password_reset(user.user_id, &mut conn).await.unwrap();
    accounts::request_password_reset(user.user_id, &mut conn).await.unwrap();

    let queued: Vec<i64> = sqlx::query_scalar(
        "SELECT (payload->>'user_id')::bigint FROM jobs WHERE job_name = 'ResetPasswordMailerJob' ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();

    assert_eq!(queued, vec![user.user_id]);
}
