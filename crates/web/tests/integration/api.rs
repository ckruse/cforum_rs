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
use cf_fixtures::{TagBuilder, TagSynonymBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use sqlx::PgPool;

use super::App;

async fn get_json(app: &App, path: &str, cookie: Option<String>) -> Value {
    let mut request = cf_fixtures::get(path);

    if let Some(cookie) = cookie {
        request = request.cookie(cookie);
    }

    serde_json::from_str(&super::body_text(request.send(&app.router).await).await).unwrap()
}

fn names(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["username"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_suggestions_match_active_users_by_substring(pool: PgPool) {
    let me = UserBuilder::new().username("Alma").activity(50).create(&pool).await;
    UserBuilder::new().username("Albert").activity(10).create(&pool).await;
    UserBuilder::new().username("Alice").activity(20).create(&pool).await;
    UserBuilder::new().username("Alfons").active(false).create(&pool).await;
    UserBuilder::new().username("Natalie").activity(5).create(&pool).await;
    UserBuilder::new().username("al_x").activity(1).create(&pool).await;
    let app = App::new(pool).await;

    let anonymous = get_json(&app, "/api/users?s=al", None).await;
    let session = super::logged_in_session(&app.store, &me).await;
    let signed_in = get_json(&app, "/api/users?s=al", Some(super::session_cookie(session))).await;
    let session = super::logged_in_session(&app.store, &me).await;
    let with_self = get_json(&app, "/api/users?s=al&self=true", Some(super::session_cookie(session))).await;
    let prefix = get_json(&app, "/api/users?s=al&match=prefix", None).await;
    let wildcard = get_json(&app, "/api/users?s=al_", None).await;
    let empty = get_json(&app, "/api/users?s=%20", None).await;

    assert_eq!(vec!["Alma", "Alice", "Albert", "Natalie", "al_x"], names(&anonymous));
    assert_eq!(vec!["Alice", "Albert", "Natalie", "al_x"], names(&signed_in));
    assert_eq!(vec!["Alma", "Alice", "Albert", "Natalie", "al_x"], names(&with_self));
    assert_eq!(vec!["Alma", "Alice", "Albert", "al_x"], names(&prefix));
    assert_eq!(vec!["al_x"], names(&wildcard));
    assert_eq!(Vec::<&str>::new(), names(&empty));
    assert!(anonymous[0].get("admin").is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn preview_renders_markdown(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/preview")
        .json(&json!({ "content": "Hallo *Welt*", "kind": "posting" }))
        .send(&app.router)
        .await;
    let body: Value = serde_json::from_str(&super::body_text(response).await).unwrap();

    assert!(body["html"].as_str().unwrap().contains("<em>Welt</em>"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn advent_preview_uses_the_calendar_heading_levels(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/preview")
        .json(&json!({ "content": "# Türchen", "kind": "advent" }))
        .send(&app.router)
        .await;
    let body: Value = serde_json::from_str(&super::body_text(response).await).unwrap();

    assert!(body["html"].as_str().unwrap().contains("<h4"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn preview_refuses_oversized_content(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/preview")
        .json(&json!({ "content": "a".repeat(65 * 1024), "kind": "mail" }))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::PAYLOAD_TOO_LARGE, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn tags_come_with_their_synonyms(pool: PgPool) {
    let tag = TagBuilder::new().tag_name("javascript").create(&pool).await;
    TagSynonymBuilder::new().tag(&tag).synonym("js").create(&pool).await;
    let app = App::new(pool).await;

    let body = get_json(&app, "/api/tags", None).await;

    assert_eq!("javascript", body[0]["tag_name"]);
    assert_eq!(json!(["js"]), body[0]["synonyms"]);
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(20, 10)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn uploaded_images_are_stored_and_delivered(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/images")
        .multipart("image", "bild.png", &png())
        .send(&app.router)
        .await;
    let body: Value = serde_json::from_str(&super::body_text(response).await).unwrap();
    let location = body["location"].as_str().unwrap();

    let path = location.strip_prefix("http://localhost:4001").unwrap();

    assert!(path.starts_with("/images/") && path.ends_with(".png"));

    let image = cf_fixtures::get(path).send(&app.router).await;

    assert_eq!(StatusCode::OK, image.status());
    assert_eq!("image/png", image.headers()["content-type"]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn uploaded_svgs_are_delivered_sandboxed(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/images")
        .multipart("image", "bild.svg", br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#)
        .send(&app.router)
        .await;
    let body: Value = serde_json::from_str(&super::body_text(response).await).unwrap();
    let path = body["location"]
        .as_str()
        .unwrap()
        .strip_prefix("http://localhost:4001")
        .unwrap()
        .to_owned();

    let image = cf_fixtures::get(&path).send(&app.router).await;

    assert_eq!("image/svg+xml", image.headers()["content-type"]);
    assert!(
        image.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .starts_with("sandbox")
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn uploads_must_be_images(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/images")
        .multipart("image", "bild.png", b"kein Bild")
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn broken_uploads_are_not_reported_as_too_large(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/images")
        .multipart("image", "bild.png", &png())
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=other")
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::BAD_REQUEST, response.status());
}
