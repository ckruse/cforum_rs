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
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::PgPool;

use super::App;

const ROOT: &str = "http://localhost:4001/";
const SUCCESS: &str = "http://localhost:4001/register/success";

const REGISTRATION: [(&str, &str); 4] = [
    ("username", "luke"),
    ("email", "luke@example.org"),
    ("password", "a very secret password"),
    ("password_confirmation", "a very secret password"),
];

async fn user_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn job_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM jobs")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn form_pages_set_form_cookie(pool: PgPool) {
    let app = App::new(pool).await;

    let pages = [
        ("/register/new", super::REGISTRATION_FORM),
        ("/register/resend", super::RESEND_CONFIRMATION_FORM),
        ("/passwords/reset", super::PASSWORD_RESET_FORM),
    ];

    for (uri, name) in pages {
        let response = cf_fixtures::get(uri).send(&app.router).await;
        assert_eq!(StatusCode::OK, response.status(), "{uri}");

        let cookie = super::set_cookie(&response, name).unwrap_or_else(|| panic!("{uri} should set {name}"));
        assert_eq!(Some(uri), cookie.path(), "{uri}");
        assert_eq!(Some(true), cookie.http_only(), "{uri}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn filled_honeypot_looks_like_success_but_creates_nothing(pool: PgPool) {
    let app = App::new(pool.clone()).await;

    let mut form = REGISTRATION.to_vec();
    form.push(("homepage", "http://spam.example"));

    let response = cf_fixtures::post("/register/new")
        .cookie(super::form_cookie(&app.state.config, super::REGISTRATION_FORM, 10))
        .form(&form)
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(SUCCESS), super::location(&response));
    assert_eq!(0, user_count(&pool).await);
    assert_eq!(0, job_count(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn submissions_without_valid_form_cookie_look_like_success_but_do_nothing(pool: PgPool) {
    let app = App::new(pool.clone()).await;
    UserBuilder::new()
        .username("leia")
        .email("leia@example.org")
        .unconfirmed()
        .create(&pool)
        .await;

    let too_fast = super::form_cookie(&app.state.config, super::REGISTRATION_FORM, 0);

    for cookie in [
        None,
        Some(too_fast),
        Some(format!("{}=forged", super::REGISTRATION_FORM)),
    ] {
        let mut request = cf_fixtures::post("/register/new");
        if let Some(cookie) = cookie.clone() {
            request = request.cookie(cookie);
        }

        let response = request.form(&REGISTRATION).send(&app.router).await;

        assert_eq!(StatusCode::SEE_OTHER, response.status(), "{cookie:?}");
        assert_eq!(Some(SUCCESS), super::location(&response), "{cookie:?}");
    }

    let resend = cf_fixtures::post("/register/resend")
        .form(&[("email", "leia@example.org")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, resend.status());
    assert_eq!(Some(ROOT), super::location(&resend));
    assert_eq!(
        Some(json!("Falls ein Benutzerkonto mit dieser E-Mail existiert, wurde die Bestätigungs-E-Mail verschickt!")),
        super::flash(&app.store, &resend).await
    );

    let reset = cf_fixtures::post("/passwords/reset")
        .form(&[("login", "leia")])
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, reset.status());
    assert_eq!(Some(ROOT), super::location(&reset));
    assert_eq!(
        Some(json!("Sofern der Account existiert, wurde die E-Mail verschickt!")),
        super::flash(&app.store, &reset).await
    );

    assert_eq!(1, user_count(&pool).await);
    assert_eq!(0, job_count(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn expired_form_redirects_back_to_form(pool: PgPool) {
    let app = App::new(pool.clone()).await;

    let response = cf_fixtures::post("/register/new")
        .cookie(super::form_cookie(&app.state.config, super::REGISTRATION_FORM, 25 * 60 * 60))
        .form(&REGISTRATION)
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/register/new"), super::location(&response));
    assert_eq!(
        Some(json!("Das Formular ist abgelaufen, bitte senden Sie es erneut ab.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(0, user_count(&pool).await);
}
