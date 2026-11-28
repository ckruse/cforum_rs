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
    let info = accounts::get_info_by_auth_token(&token, &db)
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

    assert!(accounts::get_info_by_auth_token(&token, &db).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn auth_token_of_inactive_user_is_rejected(db: PgPool) {
    let user = UserBuilder::new().active(false).create(&db).await;
    let token = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    assert!(accounts::get_info_by_auth_token(&token, &db).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rotating_returns_new_token_and_keeps_old_one_valid_for_grace_period(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let old = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    let new = accounts::rotate_auth_token(&old, super::in_one_day(), &db)
        .await
        .unwrap()
        .expect("should rotate");

    assert_ne!(old, new);
    let info = accounts::get_info_by_auth_token(&new, &db)
        .await
        .unwrap()
        .expect("new token should be valid");
    assert_eq!(user.user_id, info.user_id);
    assert!(accounts::get_info_by_auth_token(&old, &db).await.unwrap().is_some());

    sqlx::query("UPDATE remember_tokens SET replaced_at = NOW() - interval '61 seconds' WHERE replaced_at IS NOT NULL")
        .execute(&db)
        .await
        .unwrap();

    assert!(accounts::get_info_by_auth_token(&old, &db).await.unwrap().is_none());
    assert!(accounts::get_info_by_auth_token(&new, &db).await.unwrap().is_some());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn token_can_only_be_rotated_once(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let old = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    assert!(
        accounts::rotate_auth_token(&old, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        accounts::rotate_auth_token(&old, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(2, super::token_count(user.user_id, &db).await);
}
#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn expired_token_cannot_be_rotated(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let old = accounts::create_auth_token(user.user_id, Timestamp::now() - SignedDuration::from_secs(1), &db)
        .await
        .unwrap();

    assert!(
        accounts::rotate_auth_token(&old, super::in_one_day(), &db)
            .await
            .unwrap()
            .is_none()
    );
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

    assert!(accounts::get_info_by_auth_token(&a, &db).await.unwrap().is_none());
    assert!(accounts::get_info_by_auth_token(&b, &db).await.unwrap().is_some());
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
