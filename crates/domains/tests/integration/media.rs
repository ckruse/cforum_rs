use cf_domains::media::CleanImagesJob;
use cf_domains::messages;
use cf_fixtures::{MediumBuilder, MessageBuilder, ThreadBuilder};
use cf_jobs::WorkerJob;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn days_ago(days: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(24 * days))
        .to_zoned(TimeZone::UTC)
        .datetime()
        .into()
}

async fn remaining(db: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT filename FROM media ORDER BY filename")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn clean_images_deletes_old_unreferenced_images_and_their_files(pool: PgPool) {
    let state = cf_fixtures::app_state(pool.clone()).await;
    MediumBuilder::new()
        .filename("orphan.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    cf_domains::media::store(&state.config.media_dir, "orphan.png", b"png")
        .await
        .unwrap();

    CleanImagesJob
        .execute(state.clone(), &cf_fixtures::job_model::<CleanImagesJob>())
        .await
        .unwrap();

    assert_eq!(Vec::<String>::new(), remaining(&pool).await);
    assert!(!state.config.media_dir.join("orphan.png").exists());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn clean_images_keeps_referenced_and_recent_images(pool: PgPool) {
    let thread = ThreadBuilder::new().create(&pool).await;
    MessageBuilder::new()
        .thread(&thread)
        .content("![Bild](/images/in-content.png)")
        .create(&pool)
        .await;

    MediumBuilder::new()
        .filename("indexed.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("in-content.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("recent.png")
        .created_at(days_ago(13))
        .create(&pool)
        .await;
    MediumBuilder::new()
        .filename("in_content.png")
        .created_at(days_ago(15))
        .create(&pool)
        .await;
    messages::add_image_references(thread.message_id, &["indexed.png".to_owned()], &pool)
        .await
        .unwrap();

    CleanImagesJob
        .execute(cf_fixtures::app_state(pool.clone()).await, &cf_fixtures::job_model::<CleanImagesJob>())
        .await
        .unwrap();

    assert_eq!(vec!["in-content.png", "indexed.png", "recent.png"], remaining(&pool).await);
}
