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
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, UserBuilder};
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

async fn stored_options(pool: &PgPool, forum_id: Option<i64>) -> Option<serde_json::Value> {
    sqlx::query_scalar("SELECT options FROM settings WHERE forum_id IS NOT DISTINCT FROM $1 AND user_id IS NULL")
        .bind(forum_id)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_settings_are_forbidden_for_normal_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;
    let app = App::new(pool).await;
    let forum_path = format!("/admin/forums/{}/settings", forum.forum_id);

    for path in ["/admin/settings", forum_path.as_str()] {
        assert_eq!(StatusCode::FORBIDDEN, get(&app, &user, path).await.status(), "GET {path}");
        assert_eq!(StatusCode::FORBIDDEN, post(&app, &user, path, &[]).await.status(), "POST {path}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn global_settings_page_shows_all_fields_with_default_notes(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool).await;

    let response = get(&app, &admin, "/admin/settings").await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r#"name="pagination" type="number" value="""#));
    assert!(body.contains("Standard: „50“"));
    assert!(body.contains(r#"<option value="" selected>Standard („Verschachtelte Ansicht“)</option>"#));
    assert!(body.contains("Links ohne rel=nofollow"));
    assert!(!body.contains(r#"name="remove""#));
    assert!(!body.contains(r#"name="new_key""#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn global_settings_are_saved_and_emptied_fields_removed(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        &admin,
        "/admin/settings",
        &[
            ("pagination", "25"),
            ("motd", "Wartung heute Abend"),
            ("standard_view", "thread-view"),
        ],
    )
    .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/settings"), super::location(&response));
    assert_eq!(
        Some(serde_json::json!("Die Einstellungen wurden gespeichert.")),
        super::flash(&app.store, &response).await
    );
    assert_eq!(
        Some(serde_json::json!({"pagination": 25, "motd": "Wartung heute Abend", "standard_view": "thread-view"})),
        stored_options(&pool, None).await
    );
    assert_eq!(Some(25), app.state.settings(None).pagination);

    let body = super::body_text(get(&app, &admin, "/admin/settings").await).await;

    assert!(body.contains(r#"name="pagination" type="number" value="25""#));

    post(&app, &admin, "/admin/settings", &[("pagination", ""), ("motd", " "), ("standard_view", "")]).await;

    assert_eq!(Some(serde_json::json!({})), stored_options(&pool, None).await);
    assert_eq!(Some(50), app.state.settings(None).pagination);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_settings_are_rejected(pool: PgPool) {
    let admin = admin(&pool).await;
    let app = App::new(pool.clone()).await;

    let response = post(
        &app,
        &admin,
        "/admin/settings",
        &[
            ("pagination", "0"),
            ("url_black_list", "(kaputt"),
            ("max_threads", "12"),
        ],
    )
    .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r##"<a href="#setting_pagination">Threads pro Seite</a>"##));
    assert!(body.contains(r##"<a href="#setting_url_black_list">Gesperrte URLs</a>"##));
    assert!(body.contains(r#"name="max_threads" type="number" value="12""#));
    assert_eq!(None, stored_options(&pool, None).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_settings_page_shows_only_overrides(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().name("Technik").create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/settings", forum.forum_id);

    post(&app, &admin, "/admin/settings", &[("pagination", "30"), ("standard_view", "thread-view")]).await;

    let body = super::body_text(get(&app, &admin, &path).await).await;

    assert!(body.contains("Einstellungen für „Technik“"));
    assert!(body.contains("Dieses Forum verwendet überall die globalen Einstellungen."));
    assert!(!body.contains(r#"name="pagination""#));
    assert!(!body.contains(" selected>"));
    assert!(body.contains(r#"<option value="pagination">Threads pro Seite (global: „30“)</option>"#));
    assert!(!body.contains(r#"value="links_white_list""#));

    post(&app, &admin, &path, &[("max_threads", "12")]).await;

    let body = super::body_text(get(&app, &admin, &path).await).await;

    assert!(body.contains(r#"name="max_threads" type="number" value="12""#));
    assert!(body.contains("global: „150“"));
    assert!(body.contains(r#"name="remove" value="max_threads""#));
    assert!(!body.contains(r#"name="pagination""#));
    assert!(!body.contains(r#"<option value="max_threads">"#));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_settings_add_renders_an_empty_field_without_saving(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/settings", forum.forum_id);

    post(&app, &admin, "/admin/settings", &[("pagination", "30")]).await;
    post(&app, &admin, &path, &[("max_threads", "12")]).await;

    let response = post(&app, &admin, &path, &[("max_threads", "13"), ("new_key", "pagination"), ("add", "1")]).await;

    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;

    assert!(body.contains(r#"name="max_threads" type="number" value="13""#));
    assert!(body.contains(r#"name="pagination" type="number" value="""#));
    assert_eq!(Some(serde_json::json!({"max_threads": 12})), stored_options(&pool, Some(forum.forum_id)).await);

    let response = post(&app, &admin, &path, &[("max_threads", "13"), ("pagination", "20")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    let expected = format!("http://localhost:4001{path}");

    assert_eq!(Some(expected.as_str()), super::location(&response));
    assert_eq!(Some(20), app.state.settings(Some(forum.forum_id)).pagination);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_settings_remove_restores_the_global_value(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/settings", forum.forum_id);

    post(&app, &admin, "/admin/settings", &[("pagination", "30")]).await;
    post(&app, &admin, &path, &[("pagination", "20"), ("max_threads", "12")]).await;

    assert_eq!(Some(20), app.state.settings(Some(forum.forum_id)).pagination);

    let response =
        post(&app, &admin, &path, &[("pagination", "20"), ("max_threads", "14"), ("remove", "pagination")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(serde_json::json!({"max_threads": 14})), stored_options(&pool, Some(forum.forum_id)).await);
    assert_eq!(Some(30), app.state.settings(Some(forum.forum_id)).pagination);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_settings_store_empty_overrides_and_reject_empty_numbers(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;
    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/settings", forum.forum_id);

    post(&app, &admin, "/admin/settings", &[("subject_black_list", "spam")]).await;

    let response = post(&app, &admin, &path, &[("subject_black_list", ""), ("links_white_list", "x")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some(serde_json::json!({"subject_black_list": ""})), stored_options(&pool, Some(forum.forum_id)).await);
    assert_eq!(Some(Vec::new()), app.state.settings(Some(forum.forum_id)).subject_black_list);

    let response = post(&app, &admin, &path, &[("subject_black_list", ""), ("pagination", "")]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert!(
        super::body_text(response)
            .await
            .contains("Bitte geben Sie einen Wert an!")
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_settings_for_unknown_or_deleted_forums(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new().create(&pool).await;

    sqlx::query("UPDATE forums SET in_deletion = true WHERE forum_id = $1")
        .bind(forum.forum_id)
        .execute(&pool)
        .await
        .unwrap();

    let app = App::new(pool.clone()).await;
    let path = format!("/admin/forums/{}/settings", forum.forum_id);

    assert_eq!(StatusCode::NOT_FOUND, get(&app, &admin, "/admin/forums/999999/settings").await.status());

    let response = post(&app, &admin, &path, &[("pagination", "10")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(Some("http://localhost:4001/admin/forums"), super::location(&response));
    assert_eq!(None, stored_options(&pool, Some(forum.forum_id)).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn resources_are_loaded_and_can_be_overridden_per_forum(pool: PgPool) {
    let admin = admin(&pool).await;
    let forum = ForumBuilder::new()
        .slug("technik")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let app = App::new(pool.clone()).await;

    post(
        &app,
        &admin,
        "/admin/settings",
        &[
            ("css_ressource", "https://example.com/a.css"),
            ("js_ressource", "https://example.com/a.js"),
        ],
    )
    .await;
    post(&app, &admin, &format!("/admin/forums/{}/settings", forum.forum_id), &[("css_ressource", "")]).await;

    let body = super::body_text(cf_fixtures::get("/all").send(&app.router).await).await;

    assert!(body.contains(r#"<link rel="stylesheet" href="https://example.com/a.css">"#), "{body}");
    assert!(body.contains(r#"<script src="https://example.com/a.js"></script>"#), "{body}");

    let body = super::body_text(cf_fixtures::get("/technik").send(&app.router).await).await;

    assert!(!body.contains("https://example.com/a.css"), "{body}");
    assert!(body.contains(r#"<script src="https://example.com/a.js"></script>"#), "{body}");
}
