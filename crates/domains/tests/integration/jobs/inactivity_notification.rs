use cf_domains::accounts::{InactivityNotificationJob, InactivityNotificationMailerJob};
use cf_fixtures::UserBuilder;
use cf_jobs::{WorkerError, WorkerJob};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use pretty_assertions::assert_eq;
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn enqueues_one_mail_with_the_highest_limit(pool: PgPool) {
    let six_years_ago = Timestamp::now()
        .to_zoned(TimeZone::UTC)
        .checked_sub(6.years())
        .unwrap()
        .datetime();
    let user = UserBuilder::new()
        .email("rey@example.org")
        .created_at(six_years_ago)
        .create(&pool)
        .await;

    InactivityNotificationJob
        .execute(cf_fixtures::app_state(pool.clone()).await, &cf_fixtures::job_model::<InactivityNotificationJob>())
        .await
        .expect("job should succeed");

    let payloads: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = 'InactivityNotificationMailerJob'")
            .fetch_all(&pool)
            .await
            .unwrap();

    assert_eq!(vec![json!({ "user_id": user.user_id, "years": 5 })], payloads);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn sends_mail_and_marks_user(pool: PgPool) {
    let user = UserBuilder::new()
        .username("rey")
        .email("rey@example.org")
        .create(&pool)
        .await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    InactivityNotificationMailerJob {
        user_id: user.user_id,
        years: 2,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<InactivityNotificationMailerJob>())
    .await
    .expect("mail should be sent");

    let sent = state.outbox.sent();
    assert_eq!(1, sent.len());
    assert_eq!("rey@example.org", sent[0].to_email);
    assert!(sent[0].text.contains("seit mindestens zwei Jahren"), "{}", sent[0].text);

    let notified: bool =
        sqlx::query_scalar("SELECT inactivity_notification_sent_at IS NOT NULL FROM users WHERE user_id = $1")
            .bind(user.user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(notified);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_address_fails_permanently_and_notifies_admins(pool: PgPool) {
    let user = UserBuilder::new().username("rey").email("kaputt").create(&pool).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    let result = InactivityNotificationMailerJob {
        user_id: user.user_id,
        years: 2,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<InactivityNotificationMailerJob>())
    .await;

    assert!(matches!(result, Err(WorkerError::Permanent(_))), "{result:?}");
    assert!(state.outbox.sent().is_empty());

    let error_mails: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = 'InactivityNotificationErrorMailerJob'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(1, error_mails);
}
