use cf_core::CoreError;
use cf_domains::moderation_queue::{self, ReportInput};
use cf_fixtures::{MessageBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn input(reason: &str, custom_reason: &str) -> ReportInput {
    ReportInput {
        reason: reason.to_owned(),
        custom_reason: custom_reason.to_owned(),
        duplicate_url: String::new(),
    }
}

async fn entry(message_id: i64, db: &PgPool) -> (i32, bool, String, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT reported, cleared, reason, custom_reason, resolution_action FROM moderation_queue WHERE message_id = \
         $1",
    )
    .bind(message_id)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn entries(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM moderation_queue")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn clear(message_id: i64, db: &PgPool) {
    sqlx::query("UPDATE moderation_queue SET cleared = true, resolution_action = 'none' WHERE message_id = $1")
        .bind(message_id)
        .execute(db)
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
async fn same_reason_only_counts(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let first = moderation_queue::report(&message, &input("spam", ""), &mut conn)
        .await
        .unwrap();
    assert!(first.is_some());

    clear(message.message_id, &db).await;

    let second = moderation_queue::report(&message, &input("spam", ""), &mut conn)
        .await
        .unwrap();
    assert_eq!(second, None);
    assert_eq!(entry(message.message_id, &db).await, (2, true, "spam".to_owned(), None, Some("none".to_owned())));
}

#[sqlx::test(migrations = "../../migrations")]
async fn new_reason_reopens_cleared_entry(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let first = moderation_queue::report(&message, &input("spam", ""), &mut conn)
        .await
        .unwrap();
    clear(message.message_id, &db).await;

    let second = moderation_queue::report(&message, &input("custom", "Werbung"), &mut conn)
        .await
        .unwrap();
    assert_eq!(second.map(|e| e.moderation_queue_entry_id), first.map(|e| e.moderation_queue_entry_id));
    assert_eq!(entry(message.message_id, &db).await, (2, false, "custom".to_owned(), Some("Werbung".to_owned()), None));
}

#[sqlx::test(migrations = "../../migrations")]
async fn invalid_reports_are_rejected(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let result = moderation_queue::report(&message, &input("custom", ""), &mut conn).await;

    assert!(matches!(result, Err(CoreError::Validation(_))));
    assert_eq!(entries(&db).await, 0);
}
