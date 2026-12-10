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

use axum::body::Body;
use axum::http::{Response, StatusCode, header};
use cf_fixtures::{ForumBuilder, OptionsBuilder, SettingsBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, x_cache};

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn every_response_has_security_headers(pool: PgPool) {
    let app = App::new(pool).await;

    let cases = [
        (cf_fixtures::get("/login"), StatusCode::OK),
        (cf_fixtures::get("/does-not-exist"), StatusCode::NOT_FOUND),
        (cf_fixtures::post("/logout").header("sec-fetch-site", "cross-site"), StatusCode::FORBIDDEN),
    ];

    for (request, status) in cases {
        let response = request.send(&app.router).await;

        assert_eq!(status, response.status());
        assert_eq!(
            Some("same-origin"),
            response
                .headers()
                .get(header::REFERRER_POLICY)
                .and_then(|value| value.to_str().ok()),
            "{status}"
        );
        assert_eq!(
            Some("nosniff"),
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|value| value.to_str().ok()),
            "{status}"
        );
        assert!(csp(&response).contains("object-src 'none'"), "{status}");
        assert!(csp(&response).contains("worker-src 'self'"), "{status}");
        assert!(csp(&response).contains("manifest-src 'self'"), "{status}");
    }
}

fn csp(response: &Response<Body>) -> String {
    response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn policy_allows_admin_resources_of_all_forums(pool: PgPool) {
    let forum = ForumBuilder::new().slug("technik").create(&pool).await;

    SettingsBuilder::new()
        .options(
            OptionsBuilder::new()
                .js_ressource(Some("https://global.example.org/a.js".to_owned()))
                .build(),
        )
        .create(&pool)
        .await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(
            OptionsBuilder::new()
                .css_ressource(Some("https://forum.example.org/a.css".to_owned()))
                .build(),
        )
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let policy = csp(&cf_fixtures::get("/all").send(&app.router).await);

    assert!(policy.contains("script-src 'self' http://localhost:4001 https://global.example.org;"), "{policy}");
    assert!(policy.contains("style-src 'self' http://localhost:4001 https://forum.example.org;"), "{policy}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn policy_allows_own_inline_js_by_hash(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(OptionsBuilder::new().own_js(Some("alert(1);".to_owned())).build())
        .create(&pool)
        .await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/all")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    let policy = csp(&response);
    let body = super::body_text(response).await;

    assert!(policy.contains("'sha256-5jFwrAK0UV47oFbVg/iCCBbxD8X1w+QvoOUepu4C2YA='"), "{policy}");
    assert!(body.contains(r#"<script type="module">alert(1);</script>"#), "{body}");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn cached_pages_get_the_same_policy(pool: PgPool) {
    let app = App::new(pool).await;

    let first = cf_fixtures::get("/all").send(&app.router).await;
    let second = cf_fixtures::get("/all").send(&app.router).await;

    assert_eq!(Some("hit"), x_cache(&second));
    assert_eq!(csp(&first), csp(&second));
}
