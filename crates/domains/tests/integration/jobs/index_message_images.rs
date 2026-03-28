use cf_domains::messages::jobs::IndexMessageImagesJob;
use cf_fixtures::{ForumBuilder, MediumBuilder, MessageBuilder, ThreadBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
async fn replaces_references_with_embedded_images(pool: PgPool) {
    let forum = ForumBuilder::new().create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let first = MediumBuilder::new().filename("a.png").create(&pool).await.medium_id;
    let second = MediumBuilder::new().filename("b.svg").create(&pool).await.medium_id;
    let stale = MediumBuilder::new().filename("stale.png").create(&pool).await.medium_id;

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
