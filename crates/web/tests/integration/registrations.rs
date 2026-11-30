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
use cf_domains::accounts;
use cf_domains::accounts::{ResendUserConfirmationMailerJob, UserConfirmationMailerJob};
use cf_fixtures::UserBuilder;
use cf_jobs::Job;
use pretty_assertions::{assert_eq, assert_ne};
use serde_json::json;
use sqlx::PgPool;

use super::App;

const ROOT: &str = "http://localhost:4001/";
const SUCCESS: &str = "http://localhost:4001/register/success";

fn registration<'a>(username: &'a str, email: &'a str) -> [(&'static str, &'a str); 4] {
    [
        ("username", username),
        ("email", email),
        ("password", "a very secret password"),
        ("password_confirmation", "a very secret password"),
    ]
}

async fn queued(job_name: &str, pool: &PgPool) -> Vec<serde_json::Value> {
    sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = $1 ORDER BY id")
        .bind(job_name)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn user_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn confirmation_token(user_id: i64, pool: &PgPool) -> String {
    accounts::create_confirmation_token(user_id, pool)
        .await
        .unwrap()
        .expect("user should get a confirmation token")
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn registration_creates_user_and_queues_confirmation_mail(pool: PgPool) {
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::post("/register/new")
        .cookie(super::form_cookie(&app.state.config, super::REGISTRATION_FORM, 10))
        .form(&registration(" luke ", " luke@example.org "))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(SUCCESS), super::location(&response));

    let user = accounts::get_user_by_email("luke@example.org", &pool)
        .await
        .unwrap()
        .expect("user should be created");
    assert_eq!("luke", user.username);
    assert_eq!(Some("luke@example.org".to_owned()), user.email);
    assert!(!user.is_confirmed());

    assert_eq!(vec![json!({ "user_id": user.user_id })], queued(UserConfirmationMailerJob::NAME, &pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn taken_email_looks_like_success_and_queues_rogue_mail(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new().email("leia@example.org").create(&pool).await;

    let response = cf_fixtures::post("/register/new")
        .cookie(super::form_cookie(&app.state.config, super::REGISTRATION_FORM, 10))
        .form(&registration("luke", "Leia@Example.org"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(SUCCESS), super::location(&response));
    assert_eq!(1, user_count(&pool).await);

    assert_eq!(
        vec![json!({ "email": "Leia@Example.org", "rogue": true })],
        queued(ResendUserConfirmationMailerJob::NAME, &pool).await
    );
    assert!(queued(UserConfirmationMailerJob::NAME, &pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_registration_rerenders_form(pool: PgPool) {
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::post("/register/new")
        .cookie(super::form_cookie(&app.state.config, super::REGISTRATION_FORM, 10))
        .form(&registration("ab", "luke@example.org"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("Der Benutzername muss mindestens 3 Zeichen lang sein!"), "{body}");
    assert!(body.contains(r#"value="ab""#), "{body}");
    assert!(body.contains(r#"value="luke@example.org""#), "{body}");
    assert!(!body.contains("a very secret password"), "{body}");

    assert_eq!(0, user_count(&pool).await);
    assert!(queued(UserConfirmationMailerJob::NAME, &pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn logged_in_users_are_redirected(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().create(&pool).await;
    let cookie = super::session_cookie(super::logged_in_session(&app.store, &user).await);

    let requests = [
        ("GET /register/new", cf_fixtures::get("/register/new")),
        ("POST /register/new", cf_fixtures::post("/register/new").form(&registration("luke", "luke@example.org"))),
    ];

    for (label, request) in requests {
        let response = request.cookie(cookie.clone()).send(&app.router).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{label}");
        assert_eq!(Some(ROOT), super::location(&response), "{label}");
        assert_eq!(Some(json!("Sie sind bereits eingeloggt!")), super::flash(&app.store, &response).await, "{label}");
    }

    assert_eq!(1, user_count(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirm_page_shows_form_without_confirming(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().unconfirmed().create(&pool).await;
    let token = confirmation_token(user.user_id, &pool).await;

    let response = cf_fixtures::get(&format!("/register/confirm?token={token}"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(&format!(r#"name="token" value="{token}""#)), "{body}");

    let user = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert!(!user.is_confirmed());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirm_with_valid_token_confirms_user(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    let user = UserBuilder::new().unconfirmed().create(&pool).await;
    let token = confirmation_token(user.user_id, &pool).await;

    let response = cf_fixtures::post("/register/confirm")
        .form(&[("token", &token)])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(ROOT), super::location(&response));
    assert_eq!(
        Some(json!("Das Benutzerkonto wurde erfolgreich bestätigt, Sie können sich jetzt anmelden!")),
        super::flash(&app.store, &response).await
    );

    let user = accounts::get_active_user(user.user_id, &pool).await.unwrap().unwrap();
    assert!(user.is_confirmed());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirm_with_invalid_token_shows_error_page(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/register/confirm")
        .form(&[("token", "unknown")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("konnte nicht bestätigt werden"), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn resend_does_not_reveal_accounts(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new()
        .email("leia@example.org")
        .unconfirmed()
        .create(&pool)
        .await;

    for email in [" leia@example.org ", "nobody@example.org"] {
        let response = cf_fixtures::post("/register/resend")
            .cookie(super::form_cookie(&app.state.config, super::RESEND_CONFIRMATION_FORM, 10))
            .form(&[("email", email)])
            .send(&app.router)
            .await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{email}");
        assert_eq!(Some(ROOT), super::location(&response), "{email}");
        assert_eq!(
            Some(json!(
                "Falls ein Benutzerkonto mit dieser E-Mail existiert, wurde die Bestätigungs-E-Mail verschickt!"
            )),
            super::flash(&app.store, &response).await,
            "{email}"
        );
    }

    assert_eq!(
        vec![
            json!({ "email": "leia@example.org", "rogue": false }),
            json!({ "email": "nobody@example.org", "rogue": false }),
        ],
        queued(ResendUserConfirmationMailerJob::NAME, &pool).await
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn pages_render(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/register/success").send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn rate_limited_route_returns_429(pool: PgPool) {
    let app = App::new(pool).await;

    for _ in 0..20 {
        let response = cf_fixtures::post("/register/confirm")
            .form(&[("token", "unknown")])
            .send(&app.router)
            .await;
        assert_ne!(StatusCode::TOO_MANY_REQUESTS, response.status());
    }

    let response = cf_fixtures::post("/register/confirm")
        .form(&[("token", "unknown")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::TOO_MANY_REQUESTS, response.status());
    assert!(response.headers().contains_key(header::RETRY_AFTER));
}
