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

use cf_domains::accounts;
use cf_fixtures::UserBuilder;
use jiff::{SignedDuration, Timestamp};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn auth_token_resolves_to_user_info(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    let token = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    let info = accounts::renew_auth_token(&token, super::in_one_day(), &db)
        .await
        .unwrap()
        .expect("token should be valid");

    assert_eq!(user.user_id, info.user_id);
    assert_eq!(user.session_version, info.session_version);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn auth_token_is_stored_hashed(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let token = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    let stored: String = sqlx::query_scalar("SELECT token_hash FROM remember_tokens WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!(accounts::hash_token(&token), stored);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn expired_auth_token_is_rejected(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let token = accounts::create_auth_token(user.user_id, Timestamp::now() - SignedDuration::from_secs(1), &db)
        .await
        .unwrap();

    assert!(
        accounts::renew_auth_token(&token, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn auth_token_of_inactive_user_is_rejected(db: PgPool) {
    let user = UserBuilder::new().active(false).create(&db).await;
    let token = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    assert!(
        accounts::renew_auth_token(&token, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn renewing_extends_the_same_token(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let token = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    let expires_at = Timestamp::from_second(Timestamp::now().as_second() + 30 * 24 * 60 * 60).unwrap();

    accounts::renew_auth_token(&token, expires_at, &db)
        .await
        .unwrap()
        .expect("token should be renewed");

    let stored: jiff_sqlx::Timestamp =
        sqlx::query_scalar("SELECT expires_at FROM remember_tokens WHERE token_hash = $1")
            .bind(accounts::hash_token(&token))
            .fetch_one(&db)
            .await
            .unwrap();

    assert_eq!(expires_at, stored.to_jiff());
    assert_eq!(1, super::token_count(user.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_auth_token_deletes_only_that_token(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let a = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    let b = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    accounts::reset_auth_token(&a, &db).await.unwrap();

    assert!(
        accounts::renew_auth_token(&a, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        accounts::renew_auth_token(&b, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_all_tokens_only_affects_given_user(db: PgPool) {
    let luke = UserBuilder::new().username("luke").create(&db).await;
    let leia = UserBuilder::new().username("leia").create(&db).await;
    accounts::create_auth_token(luke.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    accounts::create_auth_token(luke.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    accounts::create_auth_token(leia.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    accounts::delete_all_tokens(luke.user_id, &db).await.unwrap();

    assert_eq!(0, super::token_count(luke.user_id, &db).await);
    assert_eq!(1, super::token_count(leia.user_id, &db).await);
}
