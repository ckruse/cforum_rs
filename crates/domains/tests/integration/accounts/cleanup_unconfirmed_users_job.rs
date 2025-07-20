use cf_domains::accounts::{CleanupUnconfirmedUsersJob, DeleteUserJob};
use cf_fixtures::UserBuilder;
use cf_jobs::{Job, WorkerJob};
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

async fn queued_deletions(db: &PgPool) -> Vec<i64> {
    let payloads: Vec<serde_json::Value> = sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = $1")
        .bind(DeleteUserJob::NAME)
        .fetch_all(db)
        .await
        .unwrap();

    payloads
        .into_iter()
        .map(|payload| serde_json::from_value::<DeleteUserJob>(payload).unwrap().user_id)
        .collect()
}

async fn in_deletion(user_id: i64, db: &PgPool) -> bool {
    sqlx::query_scalar("SELECT in_deletion FROM users WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn run(db: &PgPool) {
    CleanupUnconfirmedUsersJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<CleanupUnconfirmedUsersJob>())
        .await
        .expect("job should succeed");
}

#[sqlx::test(migrations = "../../migrations")]
async fn marks_only_old_unconfirmed_users(db: PgPool) {
    let old = UserBuilder::new()
        .unconfirmed()
        .created_at(days_ago(3))
        .create(&db)
        .await;
    let young = UserBuilder::new()
        .unconfirmed()
        .created_at(days_ago(1))
        .create(&db)
        .await;
    let confirmed = UserBuilder::new().created_at(days_ago(3)).create(&db).await;

    run(&db).await;

    assert!(in_deletion(old.user_id, &db).await);
    assert!(!in_deletion(young.user_id, &db).await);
    assert!(!in_deletion(confirmed.user_id, &db).await);
    assert_eq!(vec![old.user_id], queued_deletions(&db).await);

    let audits: Vec<(i64, String, Option<i64>)> =
        sqlx::query_as("SELECT relid, act, user_id FROM auditing WHERE relation = 'users'")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(vec![(old.user_id, "autodestroy".to_owned(), None)], audits);
}

#[sqlx::test(migrations = "../../migrations")]
async fn second_run_does_not_enqueue_again(db: PgPool) {
    let old = UserBuilder::new()
        .unconfirmed()
        .created_at(days_ago(3))
        .create(&db)
        .await;

    run(&db).await;
    run(&db).await;

    assert_eq!(vec![old.user_id], queued_deletions(&db).await);
}
