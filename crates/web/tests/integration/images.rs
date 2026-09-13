use axum::http::StatusCode;
use cf_domains::groups::PermissionType;
use cf_domains::messages;
use cf_fixtures::{ForumBuilder, MediumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_is_forbidden_for_non_admins(pool: PgPool) {
    let user = UserBuilder::new().create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;
    let response = cf_fixtures::get("/images")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_lists_images_for_admins(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    MediumBuilder::new().filename("listed.png").create(&pool).await;

    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::get("/images")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(super::body_text(response).await.contains("listed.png"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_removes_image_and_redirects_to_index(pool: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&pool).await;
    let medium_id = MediumBuilder::new()
        .filename("deleted.png")
        .create(&pool)
        .await
        .medium_id;

    let app = App::new(pool.clone()).await;
    let session = super::logged_in_session(&app.store, &admin).await;
    let response = cf_fixtures::post(&format!("/images/{medium_id}/delete"))
        .form(&[])
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(super::location(&response), Some("http://localhost:4001/images"));
    assert!(cf_domains::media::get_image(medium_id, &pool).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn details_lists_visible_messages_using_the_image(pool: PgPool) {
    let forum = ForumBuilder::new()
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .subject("Beitrag mit Bild")
        .create(&pool)
        .await;
    let medium_id = MediumBuilder::new().filename("used.png").create(&pool).await.medium_id;
    messages::add_image_references(message.message_id, &["used.png".to_owned()], &pool)
        .await
        .unwrap();

    let app = App::new(pool).await;
    let response = cf_fixtures::get(&format!("/images/{medium_id}/details"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::OK, response.status());
    assert!(super::body_text(response).await.contains("Beitrag mit Bild"));
}
