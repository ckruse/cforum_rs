use axum::http::StatusCode;
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, MessageBuilder, ReadMessageBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

#[sqlx::test(migrations = "../../migrations")]
async fn shows_threads_of_visible_forums_only(pool: PgPool) {
    let public = ForumBuilder::new()
        .name("Öffentlich")
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let private = ForumBuilder::new()
        .name("Geheim")
        .standard_permission(PermissionType::Private)
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&public)
        .message(MessageBuilder::new().subject("Sichtbarer Thread"))
        .create(&pool)
        .await;
    ThreadBuilder::new()
        .forum(&private)
        .message(MessageBuilder::new().subject("Geheimer Thread"))
        .create(&pool)
        .await;
    let app = App::new(pool).await;

    let response = cf_fixtures::get("/").send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains(&format!("id=\"portal-forum-{}\"", public.forum_id)));
    assert!(!body.contains(&format!("id=\"portal-forum-{}\"", private.forum_id)));
    assert!(body.contains("Sichtbarer Thread"));
    assert!(!body.contains("Geheimer Thread"));
    assert!(!body.contains("cf-portal-unread"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn shows_unread_counts_for_logged_in_users(pool: PgPool) {
    let forum = ForumBuilder::new()
        .standard_permission(PermissionType::Read)
        .create(&pool)
        .await;
    let user = UserBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    MessageBuilder::new().thread(&thread).create(&pool).await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&pool)
        .await;
    let app = App::new(pool).await;
    let session = super::logged_in_session(&app.store, &user).await;

    let response = cf_fixtures::get("/")
        .cookie(super::session_cookie(session))
        .send(&app.router)
        .await;
    assert_eq!(StatusCode::OK, response.status());

    let body = super::body_text(response).await;
    assert!(body.contains("1 ungelesene Nachricht in 1 Thread"));
    assert!(body.contains("class=\"cf-portal-unread\""));
}
