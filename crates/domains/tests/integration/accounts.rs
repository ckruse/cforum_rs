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

use cf_domains::accounts::DeleteUserJob;
use cf_jobs::Job;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use sqlx::PgPool;

mod activity;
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
        .to_zoned_datetime(TimeZone::UTC)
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
