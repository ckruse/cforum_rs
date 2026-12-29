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

use axum::http::{StatusCode, header};
use cf_core::config::Config;
use cf_domains::accounts;
use cf_domains::effects::Effects;
use cf_fixtures::UserBuilder;
use jiff::{SignedDuration, Timestamp};
use pretty_assertions::{assert_eq, assert_ne};
use serde_json::json;
use sqlx::PgPool;
use tower_cookies::cookie::SameSite;
use tower_sessions::SessionStore;

use super::{App, SESSION_COOKIE};

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn outdated_session_version_logs_out(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::TEMPORARY_REDIRECT, response.status());

    sqlx::query("UPDATE users SET session_version = session_version + 1 WHERE user_id = $1")
        .bind(user.user_id)
        .execute(&pool)
        .await
        .unwrap();
    Effects::new().user_changed(user.user_id).apply(&app.state).await;

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(app.store.load(&session).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn login_cycles_session_id(pool: PgPool) {
    let config = Config {
        secure_cookies: true,
        ..cf_fixtures::config()
    };
    let app = App::with_config(pool.clone(), config).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;
    let fixated = super::session_with(&app.store, &[("flash", json!("hello"))]).await;

    let response = cf_fixtures::post("/login")
        .cookie(super::session_cookie(fixated))
        .form(&[("login", "luke"), ("password", "secret")])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let session = super::set_cookie(&response, SESSION_COOKIE).expect("session cookie should be set");
    assert_eq!(Some(true), session.http_only());
    assert_eq!(Some(SameSite::Lax), session.same_site());
    assert_eq!(Some(true), session.secure());

    let new_id = super::session_id(&session);
    assert_ne!(fixated, new_id);
    assert!(app.store.load(&fixated).await.unwrap().is_none());

    let record = app.store.load(&new_id).await.unwrap().unwrap();
    assert_eq!(Some(&user.user_id.into()), record.data.get("user_id"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn failed_login_does_not_log_in(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;
    UserBuilder::new()
        .username("leia")
        .password("secret")
        .unconfirmed()
        .create(&pool)
        .await;

    let cases = [
        ("wrong password", "luke", "wrong"),
        ("unconfirmed user", "leia", "secret"),
    ];

    for (case, login, password) in cases {
        let response = cf_fixtures::post("/login")
            .form(&[("login", login), ("password", password)])
            .send(&app.router)
            .await;
        assert_eq!(StatusCode::UNAUTHORIZED, response.status(), "{case}");

        let logged_in = match super::set_cookie(&response, SESSION_COOKIE) {
            Some(cookie) => app
                .store
                .load(&super::session_id(&cookie))
                .await
                .unwrap()
                .is_some_and(|record| record.data.contains_key("user_id")),
            None => false,
        };
        assert!(!logged_in, "{case}");

        let body = super::body_text(response).await;
        assert!(body.contains("<title>Fehler: "), "{case}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn login_with_remember_me_sets_cookie(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;

    let without = cf_fixtures::post("/login")
        .form(&[("login", "luke"), ("password", "secret")])
        .send(&app.router)
        .await;
    assert!(super::set_cookie(&without, "remember_me").is_none());

    let with = cf_fixtures::post("/login")
        .form(&[("login", "luke"), ("password", "secret"), ("remember_me", "true")])
        .send(&app.router)
        .await;
    let cookie = super::set_cookie(&with, "remember_me").expect("remember_me cookie should be set");
    let token = super::signed_value(&app.state.config, cookie).expect("cookie should be signed");

    let info = accounts::renew_auth_token(&token, Timestamp::now() + SignedDuration::from_hours(24), &pool)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.user_id, info.user_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logout_flushes_session_and_deletes_token(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let token = accounts::create_auth_token(user.user_id, Timestamp::now() + SignedDuration::from_hours(24), &pool)
        .await
        .unwrap();

    let response = cf_fixtures::post("/logout")
        .cookie(super::session_cookie(session))
        .cookie(super::signed_remember_me(&app.state.config, &token))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    assert!(app.store.load(&session).await.unwrap().is_none());

    let cookie = super::set_cookie(&response, "remember_me").expect("cookie should be removed");
    assert!(super::is_removal(&cookie), "{cookie}");
    assert!(
        accounts::renew_auth_token(&token, Timestamp::now() + SignedDuration::from_hours(24), &pool)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn resend_offer_only_after_correct_password(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new()
        .username("leia")
        .email("leia@example.org")
        .password("secret")
        .unconfirmed()
        .create(&pool)
        .await;

    let cases = [("correct password", "secret", true), ("wrong password", "wrong", false)];

    for (case, password, offered) in cases {
        let response = cf_fixtures::post("/login")
            .form(&[("login", "leia"), ("password", password)])
            .send(&app.router)
            .await;
        assert_eq!(StatusCode::UNAUTHORIZED, response.status(), "{case}");
        assert_eq!(offered, super::set_cookie(&response, super::RESEND_CONFIRMATION_FORM).is_some(), "{case}");

        let body = super::body_text(response).await;
        assert_eq!(offered, body.contains(r#"action="http://localhost:4001/register/resend""#), "{case}");
        assert_eq!(offered, body.contains(r#"name="email" value="leia@example.org""#), "{case}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn login_is_blocked_after_too_many_failures(pool: PgPool) {
    let config = Config {
        trusted_proxies: vec![[192, 168, 0, 1].into()],
        ..cf_fixtures::config()
    };
    let app = App::with_config(pool.clone(), config).await;
    UserBuilder::new()
        .username("luke")
        .email("luke@example.org")
        .password("secret")
        .create(&pool)
        .await;
    UserBuilder::new()
        .username("leia")
        .password("secret")
        .create(&pool)
        .await;

    for login in ["luke", "luke@example.org"].repeat(5) {
        let response = cf_fixtures::post("/login")
            .header("x-real-ip", "192.0.2.1")
            .form(&[("login", login), ("password", "wrong")])
            .send(&app.router)
            .await;
        assert_eq!(StatusCode::UNAUTHORIZED, response.status(), "{login}");
    }

    let blocked = cf_fixtures::post("/login")
        .header("x-real-ip", "192.0.2.1")
        .form(&[("login", " LUKE "), ("password", "secret")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::TOO_MANY_REQUESTS, blocked.status());
    assert!(blocked.headers().contains_key(header::RETRY_AFTER));
    assert!(super::set_cookie(&blocked, SESSION_COOKIE).is_none());

    let body = super::body_text(blocked).await;
    assert!(body.contains("Zu viele fehlgeschlagene Anmeldeversuche"), "{body}");

    let other = cf_fixtures::post("/login")
        .header("x-real-ip", "192.0.2.1")
        .form(&[("login", "leia"), ("password", "secret")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, other.status());

    let other_ip = cf_fixtures::post("/login")
        .header("x-real-ip", "192.0.2.2")
        .form(&[("login", "luke"), ("password", "secret")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, other_ip.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn successful_login_resets_attempt_counter(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new()
        .username("luke")
        .password("secret")
        .create(&pool)
        .await;

    for _ in 0..9 {
        let response = cf_fixtures::post("/login")
            .form(&[("login", "luke"), ("password", "wrong")])
            .send(&app.router)
            .await;
        assert_eq!(StatusCode::UNAUTHORIZED, response.status());
    }

    let success = cf_fixtures::post("/login")
        .form(&[("login", "luke"), ("password", "secret")])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, success.status());

    let after = cf_fixtures::post("/login")
        .form(&[("login", "luke"), ("password", "wrong")])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::UNAUTHORIZED, after.status());
}
