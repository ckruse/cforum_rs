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

use axum::http::StatusCode;
use cf_domains::accounts;
use cf_fixtures::UserBuilder;
use pretty_assertions::{assert_eq, assert_ne};
use serde_json::json;
use sqlx::PgPool;
use tower_sessions::SessionStore;

use super::App;

const ROOT: &str = "http://localhost:4001/";

async fn reset_token(user_id: i64, pool: &PgPool) -> String {
    accounts::create_password_reset_token(user_id, pool)
        .await
        .unwrap()
        .expect("token should be created")
}

async fn can_log_in(password: &str, pool: &PgPool) -> bool {
    accounts::authenticate_user("luke", password, pool).await.is_ok()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_request_does_not_reveal_accounts(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().username("luke").create(&pool).await;

    let existing = cf_fixtures::post("/passwords/reset")
        .cookie(super::form_cookie(&app.state.config, super::PASSWORD_RESET_FORM, 10))
        .form(&[("login", "luke")])
        .send(&app.router)
        .await;
    let repeated = cf_fixtures::post("/passwords/reset")
        .cookie(super::form_cookie(&app.state.config, super::PASSWORD_RESET_FORM, 10))
        .form(&[("login", "luke")])
        .send(&app.router)
        .await;
    let unknown = cf_fixtures::post("/passwords/reset")
        .cookie(super::form_cookie(&app.state.config, super::PASSWORD_RESET_FORM, 10))
        .form(&[("login", "nobody")])
        .send(&app.router)
        .await;

    for response in [&existing, &repeated, &unknown] {
        assert_eq!(StatusCode::SEE_OTHER, response.status());
        assert_eq!(Some(ROOT), super::location(response));
        assert_eq!(
            Some(json!("Sofern der Account existiert, wurde die E-Mail verschickt!")),
            super::flash(&app.store, response).await
        );
    }

    let queued: Vec<String> =
        sqlx::query_scalar("SELECT payload->>'user_id' FROM jobs WHERE job_name = 'ResetPasswordMailerJob'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(vec![user.user_id.to_string()], queued);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logged_in_users_are_redirected(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let requests = [
        ("GET /passwords/reset", cf_fixtures::get("/passwords/reset")),
        ("POST /passwords/reset", cf_fixtures::post("/passwords/reset").form(&[("login", "luke")])),
        ("GET /passwords/confirm", cf_fixtures::get("/passwords/confirm?token=abc")),
        (
            "POST /passwords/confirm",
            cf_fixtures::post("/passwords/confirm").form(&[
                ("token", "abc"),
                ("password", "a"),
                ("password_confirmation", "a"),
            ]),
        ),
    ];

    for (label, request) in requests {
        let response = request.cookie(cookie.clone()).send(&app.router).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{label}");
        assert_eq!(Some(ROOT), super::location(&response), "{label}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn edit_requires_valid_token(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let token = reset_token(user.user_id, &pool).await;

    let valid = cf_fixtures::get(&format!("/passwords/confirm?token={token}"))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, valid.status());

    let invalid = cf_fixtures::get("/passwords/confirm?token=unknown")
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, invalid.status());
    assert_eq!(
        Some(json!("Das Reset-Token ist ungültig oder der User ist inaktiv!")),
        super::flash(&app.store, &invalid).await
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_validates_password(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("old-password")
        .create(&pool)
        .await;
    let token = reset_token(user.user_id, &pool).await;

    let response = cf_fixtures::post("/passwords/confirm")
        .form(&[
            ("token", &token),
            ("password", "long-enough-pw"),
            ("password_confirmation", "different-pw-1"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(super::body_text(response).await.contains("stimmen nicht überein"));
    assert!(can_log_in("old-password", &pool).await);

    let password = "ääääääääääää";
    let response = cf_fixtures::post("/passwords/confirm")
        .form(&[
            ("token", &token),
            ("password", password),
            ("password_confirmation", password),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(json!("Das Passwort wurde erfolgreich zurück gesetzt!")),
        super::flash(&app.store, &response).await
    );
    assert!(can_log_in(password, &pool).await);
    assert!(!can_log_in("old-password", &pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_rejects_invalid_token(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/passwords/confirm")
        .form(&[
            ("token", "unknown"),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(json!("Das Reset-Token ist ungültig!")), super::flash(&app.store, &response).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_logs_out_other_sessions(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::TEMPORARY_REDIRECT, response.status());

    let token = reset_token(user.user_id, &pool).await;
    let response = cf_fixtures::post("/passwords/confirm")
        .form(&[
            ("token", &token),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());
    assert!(app.store.load(&session).await.unwrap().is_none());
}

async fn is_logged_in(app: &App, session: tower_sessions::session::Id) -> bool {
    let response = cf_fixtures::get("/login")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    response.status() == StatusCode::TEMPORARY_REDIRECT
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn change_requires_login(pool: PgPool) {
    let app = App::new(pool).await;

    let requests = [
        ("GET /passwords/change", cf_fixtures::get("/passwords/change")),
        (
            "POST /passwords/change",
            cf_fixtures::post("/passwords/change").form(&[
                ("old_password", "old-password"),
                ("password", "long-enough-pw"),
                ("password_confirmation", "long-enough-pw"),
            ]),
        ),
    ];

    for (label, request) in requests {
        let response = request.send(&app.router).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{label}");
        assert_eq!(Some(ROOT), super::location(&response), "{label}");
        assert_eq!(
            Some(json!("Sie müssen eingeloggt sein, um dieses Feature zu nutzen!")),
            super::flash(&app.store, &response).await,
            "{label}"
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn change_rejects_wrong_old_password(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("old-password")
        .create(&pool)
        .await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::post("/passwords/change")
        .cookie(super::session_cookie(session))
        .form(&[
            ("old_password", "wrong-password"),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    let body = super::body_text(response).await;
    assert!(body.contains("Das aktuelle Passwort ist falsch!"));
    assert!(!body.contains("wrong-password"));
    assert!(!body.contains("long-enough-pw"));
    assert!(can_log_in("old-password", &pool).await);
    assert!(is_logged_in(&app, session).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn change_keeps_current_session_and_logs_out_others(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("old-password")
        .create(&pool)
        .await;
    let current = super::logged_in_session(&app.store, &user).await;
    let other = super::logged_in_session(&app.store, &user).await;

    assert!(is_logged_in(&app, other).await);

    let response = cf_fixtures::post("/passwords/change")
        .cookie(super::session_cookie(current))
        .form(&[
            ("old_password", "old-password"),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(ROOT), super::location(&response));
    assert_eq!(Some(json!("Das Passwort wurde erfolgreich geändert!")), super::flash(&app.store, &response).await);

    let cookie = super::set_cookie(&response, super::SESSION_COOKIE).expect("session cookie should be set");
    let new_id = super::session_id(&cookie);
    assert_ne!(current, new_id);
    assert!(app.store.load(&current).await.unwrap().is_none());

    assert!(is_logged_in(&app, new_id).await);
    assert!(!is_logged_in(&app, other).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn change_fails_for_user_deactivated_after_login(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("old-password")
        .create(&pool)
        .await;
    let session = super::logged_in_session(&app.store, &user).await;

    assert!(is_logged_in(&app, session).await);

    sqlx::query("UPDATE users SET active = false WHERE user_id = $1")
        .bind(user.user_id)
        .execute(&pool)
        .await
        .unwrap();

    let response = cf_fixtures::post("/passwords/change")
        .cookie(super::session_cookie(session))
        .form(&[
            ("old_password", "old-password"),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/passwords/change"), super::location(&response));
    assert_eq!(Some(json!("Das Passwort konnte nicht geändert werden!")), super::flash(&app.store, &response).await);

    let encrypted_password: String = sqlx::query_scalar("SELECT encrypted_password FROM users WHERE user_id = $1")
        .bind(user.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(user.encrypted_password, encrypted_password);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn change_replaces_remember_me_token(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("old-password")
        .create(&pool)
        .await;
    let session = super::logged_in_session(&app.store, &user).await;
    let expires = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24);
    let old_token = accounts::create_auth_token(user.user_id, expires, &pool).await.unwrap();

    let response = cf_fixtures::post("/passwords/change")
        .cookie(super::session_cookie(session))
        .cookie(super::signed_remember_me(&app.state.config, &old_token))
        .form(&[
            ("old_password", "old-password"),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());

    let cookie = super::set_cookie(&response, "remember_me").expect("remember_me cookie should be set");
    let new_token = super::signed_value(&app.state.config, cookie).expect("cookie should be signed");
    assert_ne!(old_token, new_token);

    assert!(
        accounts::get_info_by_auth_token(&old_token, &pool)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        accounts::get_info_by_auth_token(&new_token, &pool)
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn change_without_remember_me_sets_no_cookie(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new()
        .username("luke")
        .password("old-password")
        .create(&pool)
        .await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::post("/passwords/change")
        .cookie(super::session_cookie(session))
        .form(&[
            ("old_password", "old-password"),
            ("password", "long-enough-pw"),
            ("password_confirmation", "long-enough-pw"),
        ])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(super::set_cookie(&response, "remember_me").is_none());
}
