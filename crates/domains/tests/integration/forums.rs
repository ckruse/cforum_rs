use cf_domains::forums::{self, ForumStatsJob};
use cf_fixtures::{ForumBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn utc(offset: SignedDuration) -> DateTime {
    (Timestamp::now() + offset).to_zoned(TimeZone::UTC).datetime().into()
}

#[sqlx::test(migrations = "../../migrations")]
async fn stats_job_counts_threads_and_messages(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    MessageBuilder::new().thread(&thread).create(&db).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;

    ForumStatsJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<ForumStatsJob>())
        .await
        .expect("job should succeed");

    let totals: (i64, i64) =
        sqlx::query_as("SELECT SUM(threads)::bigint, SUM(messages)::bigint FROM forum_stats WHERE forum_id = $1")
            .bind(forum.forum_id)
            .fetch_one(&db)
            .await
            .unwrap();

    assert_eq!((1, 2), totals);
}

#[sqlx::test(migrations = "../../migrations")]
async fn period_skips_deleted_messages_and_drafts(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let rey = UserBuilder::new().username("Rey").create(&db).await;
    let kylo = UserBuilder::new().username("Kylo").create(&db).await;
    let css = TagBuilder::new().tag_name("css").create(&db).await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().user_id(rey.user_id).author("Rey"))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(rey.user_id)
        .author("Rey")
        .create(&db)
        .await;

    for message in [MessageBuilder::new().deleted(true), MessageBuilder::new().draft(true)] {
        let hidden = message
            .thread(&thread)
            .user_id(kylo.user_id)
            .author("Kylo")
            .create(&db)
            .await;
        MessageTagBuilder::new().tag(&css).message(&hidden).create(&db).await;
    }

    MessageTagBuilder::new()
        .tag(&css)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    let mut conn = db.acquire().await.unwrap();
    let period = forums::period(
        &[forum.forum_id],
        utc(SignedDuration::from_hours(-1)),
        utc(SignedDuration::from_hours(1)),
        &mut conn,
    )
    .await
    .unwrap();

    assert_eq!((2, 1, 1), (period.messages, period.threads, period.authors));
    assert_eq!(
        vec![("css".to_owned(), 1)],
        period
            .tags
            .into_iter()
            .map(|t| (t.tag_name, t.count))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        vec![("Rey".to_owned(), 2)],
        period
            .users
            .into_iter()
            .map(|u| (u.username, u.count))
            .collect::<Vec<_>>()
    );
}
