use axum::http::{StatusCode, header};
use cf_fixtures::{CiteBuilder, TagBuilder, UserBuilder};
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

#[sqlx::test(migrations = "../../migrations")]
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

#[sqlx::test(migrations = "../../migrations")]
async fn preview_renders_markdown(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/preview")
        .json(&json!({ "content": "Hallo *Welt*", "kind": "posting" }))
        .send(&app.router)
        .await;
    let body: Value = serde_json::from_str(&super::body_text(response).await).unwrap();

    assert!(body["html"].as_str().unwrap().contains("<em>Welt</em>"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn preview_refuses_oversized_content(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/preview")
        .json(&json!({ "content": "a".repeat(65 * 1024), "kind": "mail" }))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::PAYLOAD_TOO_LARGE, response.status());
}

#[sqlx::test(migrations = "../../migrations")]
async fn tags_come_with_their_synonyms(pool: PgPool) {
    let tag = TagBuilder::new().tag_name("javascript").create(&pool).await;
    sqlx::query!("INSERT INTO tag_synonyms (tag_id, synonym) VALUES ($1, 'js')", tag.tag_id)
        .execute(&pool)
        .await
        .unwrap();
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

#[sqlx::test(migrations = "../../migrations")]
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

#[sqlx::test(migrations = "../../migrations")]
async fn uploads_must_be_images(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/images")
        .multipart("image", "bild.png", b"kein Bild")
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
}

#[sqlx::test(migrations = "../../migrations")]
async fn broken_uploads_are_not_reported_as_too_large(pool: PgPool) {
    let app = App::new(pool).await;

    let response = cf_fixtures::post("/api/images")
        .multipart("image", "bild.png", &png())
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=other")
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::BAD_REQUEST, response.status());
}

#[sqlx::test(migrations = "../../migrations")]
async fn vote_cite_returns_new_score_or_rejects_anonymous_users(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;
    let cite = CiteBuilder::new().create(&pool).await;
    let url = format!("/api/cites/{}/vote", cite.cite_id);

    let app = App::new(pool).await;

    let response = cf_fixtures::post(&url)
        .json(&json!({ "type": "up" }))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::FORBIDDEN, response.status());

    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::post(&url)
        .json(&json!({ "type": "up" }))
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());

    let body: Value = serde_json::from_str(&super::body_text(response).await).unwrap();
    assert_eq!(body["vote"], "up");
    assert_eq!(body["score_title"], "Bewertung: +1");
}
