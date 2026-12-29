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
use tower_sessions::SessionStore;

use super::{App, SESSION_COOKIE};

async fn expires_at(token: &str, pool: &PgPool) -> Timestamp {
    let expires_at: jiff_sqlx::Timestamp =
        sqlx::query_scalar("SELECT expires_at FROM remember_tokens WHERE token_hash = $1")
            .bind(accounts::hash_token(token))
            .fetch_one(pool)
            .await
            .unwrap();

    expires_at.to_jiff()
}

async fn create_token(user_id: i64, pool: &PgPool) -> String {
    accounts::create_auth_token(user_id, Timestamp::now() + SignedDuration::from_hours(24), pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn same_token_signs_in_repeatedly(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let token = create_token(user.user_id, &pool).await;

    for _ in 0..2 {
        let previous = expires_at(&token, &pool).await;

        let response = cf_fixtures::get("/login")
            .cookie(super::signed_remember_me(&app.state.config, &token))
            .send(&app.router)
            .await;

        let session = super::set_cookie(&response, SESSION_COOKIE).expect("a session should be created");
        let record = app
            .store
            .load(&super::session_id(&session))
            .await
            .unwrap()
            .expect("session should be stored");
        assert_eq!(Some(&user.user_id.into()), record.data.get("user_id"));
        assert_eq!(Some(&user.session_version.into()), record.data.get("session_version"));

        let cookie = super::set_cookie(&response, "remember_me").expect("cookie should be renewed");
        assert_eq!(Some(token.clone()), super::signed_value(&app.state.config, cookie));
        assert!(expires_at(&token, &pool).await > previous);
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_token_removes_cookie(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/login")
        .cookie(super::signed_remember_me(&app.state.config, "unknown"))
        .send(&app.router)
        .await;

    let cookie = super::set_cookie(&response, "remember_me").expect("cookie should be removed");
    assert!(super::is_removal(&cookie), "{cookie}");
    assert!(super::set_cookie(&response, SESSION_COOKIE).is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unsigned_cookie_is_ignored(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let token = create_token(user.user_id, &pool).await;
    let previous = expires_at(&token, &pool).await;

    let response = cf_fixtures::get("/login")
        .cookie(format!("remember_me={token}"))
        .send(&app.router)
        .await;

    assert!(super::set_cookie(&response, SESSION_COOKIE).is_none());
    assert_eq!(previous, expires_at(&token, &pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn existing_session_renews_only_once_a_day(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let token = create_token(user.user_id, &pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    for renewed in [true, false] {
        let previous = expires_at(&token, &pool).await;

        let response = cf_fixtures::get("/login")
            .cookie(super::session_cookie(session))
            .cookie(super::signed_remember_me(&app.state.config, &token))
            .send(&app.router)
            .await;

        assert_eq!(renewed, super::set_cookie(&response, "remember_me").is_some());
        assert_eq!(renewed, expires_at(&token, &pool).await > previous);
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn static_files_skip_remember_me(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let token = create_token(user.user_id, &pool).await;
    let previous = expires_at(&token, &pool).await;

    let response = cf_fixtures::get("/assets/css/app.css")
        .cookie(super::signed_remember_me(&app.state.config, &token))
        .send(&app.router)
        .await;

    assert!(super::set_cookie(&response, "remember_me").is_none());
    assert_eq!(previous, expires_at(&token, &pool).await);
}
