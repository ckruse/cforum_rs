use cf_fixtures::{ForumBuilder, MessageBuilder, ThreadBuilder};
use cf_jobs::WorkerJob;
use cf_web::jobs::messages::IndexMessageImagesJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn medium(filename: &str, db: &PgPool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO media (filename, orig_name, content_type, created_at, updated_at) VALUES ($1, $1, 'image/png', \
         NOW(), NOW()) RETURNING medium_id",
    )
    .bind(filename)
    .fetch_one(db)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
async fn replaces_references_with_embedded_images(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let first = medium("a.png", &pool).await;
    let second = medium("b.svg", &pool).await;
    let stale = medium("stale.png", &pool).await;

    let content = "[![A](/images/a.png?size=medium)](/images/a.png)\n\n![B](/images/b.svg)\n\n![X](/images/unknown.png) ![E](https://example.org/a.png)";
    let message = MessageBuilder::new()
        .thread(&thread)
        .content(content)
        .create(&pool)
        .await;

    sqlx::query("INSERT INTO messages_media (message_id, medium_id) VALUES ($1, $2)")
        .bind(message.message_id)
        .bind(stale)
        .execute(&pool)
        .await
        .unwrap();

    let state = cf_fixtures::app_state(pool.clone()).await;

    IndexMessageImagesJob {
        message_id: message.message_id,
    }
    .execute(state, &cf_fixtures::job_model::<IndexMessageImagesJob>())
    .await
    .unwrap();

    let media: Vec<i64> =
        sqlx::query_scalar("SELECT medium_id FROM messages_media WHERE message_id = $1 ORDER BY medium_id")
            .bind(message.message_id)
            .fetch_all(&pool)
            .await
            .unwrap();

    assert_eq!(vec![first, second], media);
}
