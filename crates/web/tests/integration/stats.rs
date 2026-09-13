use axum::http::StatusCode;
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_fixtures::{ForumBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

async fn forum(pool: &PgPool, slug: &str, permission: PermissionType) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .standard_permission(permission)
        .create(pool)
        .await
}

async fn tagged_thread(pool: &PgPool, forum: &Forum, tag_name: &str) {
    let tag = TagBuilder::new().tag_name(tag_name).create(pool).await;
    let thread = ThreadBuilder::new().forum(forum).create(pool).await;

    MessageTagBuilder::new()
        .tag(&tag)
        .message_id(thread.message_id)
        .create(pool)
        .await;
}

async fn get(app: &App, path: &str) -> String {
    let response = cf_fixtures::get(path).send(&app.router).await;
    assert_eq!(StatusCode::OK, response.status());

    super::body_text(response).await
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn all_stats_hide_private_forums(pool: PgPool) {
    let public = forum(&pool, "self", PermissionType::Read).await;
    let private = forum(&pool, "intern", PermissionType::Private).await;
    tagged_thread(&pool, &public, "offen").await;
    tagged_thread(&pool, &private, "geheim").await;

    let app = App::new(pool).await;
    let body = get(&app, "/all/stats").await;

    assert!(body.contains("Foren-Statistiken für alle Foren"));
    assert!(body.contains("ein Beitrag in einem Thread von einem Autor"));
    assert!(body.contains(">offen</a>"));
    assert!(!body.contains("geheim"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_stats_name_the_forum(pool: PgPool) {
    forum(&pool, "self", PermissionType::Read).await;

    let app = App::new(pool).await;
    let body = get(&app, "/self/stats").await;

    assert!(body.contains("Foren-Statistiken für das Forum „Forum self“"));
}
