use cf_domains::accounts;
use cf_fixtures::{MessageBuilder, UserBuilder};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::days_ago;

fn years_ago(years: i64) -> DateTime {
    Timestamp::now()
        .to_zoned(TimeZone::UTC)
        .checked_sub(years.years())
        .unwrap()
        .datetime()
        .into()
}

#[sqlx::test(migrations = "../../migrations")]
async fn finds_quiet_users_on_their_anniversary(db: PgPool) {
    let quiet = UserBuilder::new()
        .email("quiet@example.org")
        .created_at(years_ago(2))
        .create(&db)
        .await;
    let chatty = UserBuilder::new()
        .email("chatty@example.org")
        .created_at(years_ago(2))
        .create(&db)
        .await;
    UserBuilder::new()
        .email("other-day@example.org")
        .created_at(years_ago(2).to_jiff().checked_sub(1.day()).unwrap())
        .create(&db)
        .await;
    UserBuilder::new()
        .email("warned@example.org")
        .created_at(years_ago(2))
        .inactivity_notification_sent_at(days_ago(1))
        .create(&db)
        .await;

    for _ in 0..2 {
        MessageBuilder::new().user_id(chatty.user_id).create(&db).await;
    }

    let candidates = accounts::inactivity_candidates(2, 2, &db).await.unwrap();

    assert_eq!(vec![quiet.user_id], candidates);
}
