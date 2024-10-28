use jiff::{SignedDuration, Timestamp};
use sqlx::PgPool;

mod authors;
mod change_password;
mod clean_tokens_job;
mod cleanup_unconfirmed_users_job;
mod delete_user_job;
mod registrations;
mod remember;
mod reset_token;
mod session_user;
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
