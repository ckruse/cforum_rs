use axum::body::Body;
use axum::http::{Response, StatusCode};
use cf_domains::forums::Forum;
use cf_domains::groups::PermissionType;
use cf_domains::messages::Message;
use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::App;

const SLUG: &str = "/2024/nov/23/gemeldet";

struct Setup {
    forum: Forum,
    message: Message,
}

async fn setup(pool: &PgPool, archived: bool) -> Setup {
    let forum = ForumBuilder::new()
        .slug("self")
        .standard_permission(PermissionType::Write)
        .create(pool)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug(SLUG)
        .archived(archived)
        .create(pool)
        .await;
    let message = MessageBuilder::new().thread(&thread).create(pool).await;

    Setup { forum, message }
}

async fn post(app: &App, setup: &Setup, form: &[(&str, &str)]) -> Response<Body> {
    let path = format!("/{}{SLUG}/{}/flag", setup.forum.slug, setup.message.message_id);

    cf_fixtures::post(&path).form(form).send(&app.router).await
}

async fn entries(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM moderation_queue")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn mail_jobs(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'ModerationMailerJob'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn anonymous_users_flag_messages(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &[("reason", "spam")]).await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert_eq!(entries(&pool).await, 1);
    assert_eq!(mail_jobs(&pool).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archived_messages_cannot_be_flagged(pool: PgPool) {
    let setup = setup(&pool, true).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &[("reason", "spam")]).await;

    assert_eq!(StatusCode::FORBIDDEN, response.status());
    assert_eq!(entries(&pool).await, 0);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn custom_reason_requires_text(pool: PgPool) {
    let setup = setup(&pool, false).await;
    let app = App::new(pool.clone()).await;

    let response = post(&app, &setup, &[("reason", "custom"), ("custom_reason", "  ")]).await;

    assert_eq!(StatusCode::UNPROCESSABLE_ENTITY, response.status());
    assert_eq!(entries(&pool).await, 0);
}
