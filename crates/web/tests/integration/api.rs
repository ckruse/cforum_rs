use axum::http::{StatusCode, header};
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use serde_json::Value;
use sqlx::PgPool;

use super::App;

async fn suggestions(app: &App, path: &str, cookie: Option<String>) -> Value {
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

    let anonymous = suggestions(&app, "/api/users?s=al", None).await;
    let session = super::logged_in_session(&app.store, &me).await;
    let signed_in = suggestions(&app, "/api/users?s=al", Some(super::session_cookie(session))).await;
    let wildcard = suggestions(&app, "/api/users?s=al_", None).await;
    let empty = suggestions(&app, "/api/users?s=%20", None).await;

    assert_eq!(vec!["Alma", "Alice", "Albert", "Natalie", "al_x"], names(&anonymous));
    assert_eq!(vec!["Alice", "Albert", "Natalie", "al_x"], names(&signed_in));
    assert_eq!(vec!["al_x"], names(&wildcard));
    assert_eq!(Vec::<&str>::new(), names(&empty));
    assert!(anonymous[0].get("admin").is_none());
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
