use cf_domains::accounts::{self, CleanTokensJob};
use cf_fixtures::UserBuilder;
use cf_jobs::{Job, JobStatus, Model, WorkerJob};
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::ToSqlx;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn job_model() -> Model {
    let now = Timestamp::now().to_sqlx();

    Model {
        id: 1,
        job_name: CleanTokensJob::NAME.to_owned(),
        queue: CleanTokensJob::QUEUE.to_owned(),
        payload: serde_json::Value::Null,
        status: JobStatus::Running,
        attempts: 1,
        max_attempts: 1,
        run_at: now,
        started_at: Some(now),
        errors: Vec::new(),
        finished_at: None,
        dedup_key: None,
        inserted_at: now,
        updated_at: now,
    }
}

async fn mark_replaced(token: &str, seconds_ago: i64, db: &PgPool) {
    sqlx::query("UPDATE remember_tokens SET replaced_at = NOW() - make_interval(secs => $2) WHERE token_hash = $1")
        .bind(accounts::hash_token(token))
        .bind(seconds_ago as f64)
        .execute(db)
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
async fn removes_expired_and_outdated_replaced_tokens(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let expired_at = Timestamp::now() - SignedDuration::from_secs(1);

    let valid = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    accounts::create_auth_token(user.user_id, expired_at, &db)
        .await
        .unwrap();
    let replaced_long_ago = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    let replaced_recently = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    mark_replaced(&replaced_long_ago, 61, &db).await;
    mark_replaced(&replaced_recently, 30, &db).await;

    CleanTokensJob
        .execute(cf_fixtures::app_state(db.clone()).await, &job_model())
        .await
        .expect("job should succeed");

    let mut remaining: Vec<String> = sqlx::query_scalar("SELECT token_hash FROM remember_tokens")
        .fetch_all(&db)
        .await
        .unwrap();
    remaining.sort();

    let mut expected = vec![accounts::hash_token(&valid), accounts::hash_token(&replaced_recently)];
    expected.sort();

    assert_eq!(expected, remaining);
}
