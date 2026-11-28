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
use axum::http::{Response, StatusCode};
use cf_domains::accounts::User;
use cf_domains::redirections;
use cf_fixtures::{RedirectionBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn get(app: &App, user: &User, path: &str) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::get(path)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn post(app: &App, user: &User, path: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = super::logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .form(form)
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await
}

async fn admin(pool: &PgPool) -> User {
    UserBuilder::new().username("Chefin").admin(true).create(pool).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_redirections_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let redirection_id = RedirectionBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let edit = format!("/admin/redirections/{redirection_id}/edit");
    let delete = format!("/admin/redirections/{redirection_id}/delete");

    for path in ["/admin/redirections", "/admin/redirections/new", edit.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, &user, path).await.status(), "GET {path}");
    }

    for path in ["/admin/redirections", edit.as_str(), delete.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_lists_and_searches_redirections(pool: PgPool) {
    let admin = admin(&pool).await;
    let redirection_id = RedirectionBuilder::new()
        .path("/archiv/alt")
        .destination("/forum/neu")
        .http_status(302)
        .comment("Umzug")
        .create(&pool)
        .await;
    RedirectionBuilder::new()
        .path("/sonstwas")
        .destination("/")
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let body = super::body_text(get(&app, &admin, "/admin/redirections").await).await;

    assert!(body.contains(&format!(
        r#"<a href="http://localhost:4001/admin/redirections/{redirection_id}/edit">/archiv/alt</a>"#
    )));
    assert!(body.contains(r#"<span class="cell-label" aria-hidden="true">Ziel: </span>/forum/neu"#));
    assert!(body.contains(r#"<span class="cell-label" aria-hidden="true">Status: </span>302"#));
    assert!(body.contains(r#"<span class="cell-label" aria-hidden="true">Kommentar: </span>Umzug"#));

    let body = super::body_text(get(&app, &admin, "/admin/redirections?s=archiv").await).await;

    assert!(body.contains("/archiv/alt"));
    assert!(!body.contains("/sonstwas"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_creates_redirection_and_it_redirects(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let form = super::body_text(get(&app, &admin, "/admin/redirections/new").await).await;

    assert!(form.contains(r#"<option value="301" selected>301 – dauerhaft verschoben</option>"#));

    let response = post(
        &app,
        &admin,
        "/admin/redirections",
        &[
            ("path", "/gibts-nicht"),
            ("destination", "/ziel"),
            ("http_status", "301"),
            ("comment", ""),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/redirections"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Weiterleitung für „/gibts-nicht“ wurde angelegt.")),
        super::flash(&app.store, &response).await
    );

    let response = cf_fixtures::get("/gibts-nicht").send(&app.router).await;

    assert_eq!(StatusCode::MOVED_PERMANENTLY, response.status());
    assert_eq!(Some("/ziel"), super::location(&response));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_create_rejects_invalid_input(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    let response = post(
        &app,
        &admin,
        "/admin/redirections",
        &[("path", "ohne-slash"), ("destination", "/ziel"), ("http_status", "301")],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains("<title>Fehler: Neue Weiterleitung"));
    assert!(body.contains(r##"<a href="#redirection_path">Pfad</a>"##));
    assert!(body.contains("Der Pfad muss mit genau einem / beginnen!"));
    assert!(body.contains(r#"aria-describedby="path-errors path-help" aria-invalid="true""#));
    assert!(body.contains(r#"value="ohne-slash""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_updates_redirection(pool: PgPool) {
    let admin = admin(&pool).await;
    let redirection_id = RedirectionBuilder::new()
        .path("/alt")
        .destination("/a")
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/redirections/{redirection_id}/edit");

    let form = super::body_text(get(&app, &admin, &path).await).await;

    assert!(form.contains(r#"value="/alt""#));

    let response = post(
        &app,
        &admin,
        &path,
        &[
            ("path", "/alt"),
            ("destination", "/b"),
            ("http_status", "307"),
            ("comment", "neu"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Weiterleitung für „/alt“ wurde gespeichert.")),
        super::flash(&app.store, &response).await
    );

    let redirection = redirections::get_redirection(redirection_id, &pool)
        .await
        .unwrap()
        .unwrap();

    assert_eq!("/b", redirection.destination);
    assert_eq!(307, redirection.http_status);
    assert_eq!(Some("neu".to_owned()), redirection.comment);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_deletes_redirection(pool: PgPool) {
    let admin = admin(&pool).await;
    let redirection_id = RedirectionBuilder::new().path("/weg").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/redirections/{redirection_id}/delete");

    let list = super::body_text(get(&app, &admin, "/admin/redirections").await).await;

    assert!(list.contains(&format!(r#"action="http://localhost:4001{path}""#)));
    assert!(list.contains(r#"data-confirm="Weiterleitung wirklich löschen?""#));

    let confirm = post(&app, &admin, &path, &[]).await;

    assert_eq!(StatusCode::OK, confirm.status());

    let confirm = super::body_text(confirm).await;

    assert!(confirm.contains("Ja, Weiterleitung löschen"));
    assert!(confirm.contains(r#"<input type="hidden" name="confirmed" value="1">"#));
    assert!(
        redirections::get_redirection(redirection_id, &pool)
            .await
            .unwrap()
            .is_some()
    );

    let response = post(&app, &admin, &path, &[("confirmed", "1")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(
        Some(serde_json::json!("Die Weiterleitung für „/weg“ wurde gelöscht.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(None, redirections::get_redirection(redirection_id, &pool).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_redirection_pages_return_not_found_for_unknown_id(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    assert_eq!(StatusCode::NOT_FOUND, get(&app, &admin, "/admin/redirections/4711/edit").await.status());

    for form in [&[][..], &[("confirmed", "1")][..]] {
        let response = post(&app, &admin, "/admin/redirections/4711/delete", form).await;

        assert_eq!(StatusCode::NOT_FOUND, response.status(), "{form:?}");
    }

    let response = post(
        &app,
        &admin,
        "/admin/redirections/4711/edit",
        &[("path", "/a"), ("destination", "/b"), ("http_status", "301")],
    )
    .await;

    assert_eq!(StatusCode::NOT_FOUND, response.status());
}
