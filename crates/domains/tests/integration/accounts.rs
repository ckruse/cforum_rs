use cf_domains::accounts::DeleteUserJob;
use cf_jobs::Job;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use sqlx::PgPool;

mod authors;
mod change_password;
mod clean_tokens_job;
mod cleanup_unconfirmed_users_job;
mod delete_user_job;
mod inactivity;
mod new_profiles;
mod registrations;
mod remember;
mod reset_token;
mod session_user;
mod user_cleanup_job;
mod users;

fn in_one_day() -> Timestamp {
    Timestamp::now() + SignedDuration::from_hours(24)
}

async fn token_count(user_id: i64, db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM remember_tokens WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

pub(super) fn days_ago(days: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(24 * days))
        .to_zoned(TimeZone::UTC)
        .datetime()
        .into()
}

pub(super) async fn queued_deletions(db: &PgPool) -> Vec<i64> {
    let payloads: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = $1 ORDER BY id")
            .bind(DeleteUserJob::NAME)
            .fetch_all(db)
            .await
            .unwrap();

    payloads
        .into_iter()
        .map(|payload| serde_json::from_value::<DeleteUserJob>(payload).unwrap().user_id)
        .collect()
}
