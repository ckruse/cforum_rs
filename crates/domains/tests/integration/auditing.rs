use cf_domains::accounts::{self, RegistrationData};
use cf_domains::auditing::AuditingCleanupJob;
use cf_fixtures::AuditEntryBuilder;
use cf_jobs::WorkerJob;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn insert_entry(relid: i64, months_ago: i64, db: &PgPool) {
    let created_at = Timestamp::now().to_zoned(TimeZone::UTC).datetime() - months_ago.months();

    AuditEntryBuilder::new()
        .relation("tags")
        .relid(relid)
        .act("create")
        .created_at(created_at)
        .create(db)
        .await;
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn user_snapshot_omits_secrets(db: PgPool) {
    let data = RegistrationData {
        username: "luke".to_owned(),
        email: "luke@example.org".to_owned(),
        password: "a very secret password".to_owned(),
        password_confirmation: "a very secret password".to_owned(),
    };

    let mut conn = db.acquire().await.unwrap();
    let accounts::Create::Created(user) = accounts::create_user(&data, &[], &mut conn).await.unwrap() else {
        panic!("expected a new user");
    };

    let (relid, act, user_id, contents): (i64, String, Option<i64>, serde_json::Value) =
        sqlx::query_as("SELECT relid, act, user_id, contents::jsonb FROM auditing WHERE relation = 'users'")
            .fetch_one(&db)
            .await
            .unwrap();

    assert_eq!((user.user_id, "create", None), (relid, act.as_str(), user_id));
    assert_eq!(Some("luke"), contents["username"].as_str());

    for secret in ["encrypted_password", "confirmation_token"] {
        assert!(contents.get(secret).is_none(), "{secret} leaked into the audit log");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn cleanup_removes_entries_older_than_a_year(db: PgPool) {
    insert_entry(1, 13, &db).await;
    insert_entry(2, 11, &db).await;

    AuditingCleanupJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<AuditingCleanupJob>())
        .await
        .expect("job should succeed");

    let remaining: Vec<i64> = sqlx::query_scalar("SELECT relid FROM auditing")
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(vec![2], remaining);
}
