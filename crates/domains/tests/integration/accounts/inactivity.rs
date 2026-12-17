/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use cf_core::time;
use cf_domains::accounts;
use cf_fixtures::{MessageBuilder, UserBuilder};
use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::days_ago;

fn years_ago(years: i64) -> DateTime {
    Timestamp::now()
        .to_zoned_datetime(TimeZone::UTC)
        .checked_sub(years.years())
        .unwrap()
        .datetime()
        .into()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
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
        .email("admin@example.org")
        .admin(true)
        .created_at(years_ago(2))
        .create(&db)
        .await;
    UserBuilder::new()
        .email("protected@example.org")
        .protected(true)
        .created_at(years_ago(2))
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

    let today = time::now_utc().date();
    let candidates = accounts::inactivity_candidates(2, 2, today, &db).await.unwrap();

    assert_eq!(vec![quiet.user_id], candidates);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn considers_leap_day_registrations_on_february_28_in_common_years(db: PgPool) {
    let leap_day = UserBuilder::new()
        .email("leap@example.org")
        .created_at(DateTime::from(date(2024, 2, 29).at(12, 0, 0, 0)))
        .create(&db)
        .await;
    let feb_28 = UserBuilder::new()
        .email("feb28@example.org")
        .created_at(DateTime::from(date(2024, 2, 28).at(12, 0, 0, 0)))
        .create(&db)
        .await;

    let candidates = |today| accounts::inactivity_candidates(2, 2, today, &db);

    assert_eq!(vec![leap_day.user_id, feb_28.user_id], candidates(date(2027, 2, 28)).await.unwrap());
    assert_eq!(vec![feb_28.user_id], candidates(date(2028, 2, 28)).await.unwrap());
}
