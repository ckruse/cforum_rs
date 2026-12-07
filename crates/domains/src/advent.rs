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

use cf_core::CoreError;
use jiff::civil::Date;
use sqlx::PgExecutor;

mod admin;

pub use admin::{DayData, DayRecord, create_day, delete_day, get_day, update_day};

pub const DAYS: i8 = 24;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Day {
    pub id: i64,
    pub date: jiff_sqlx::Date,
    pub subject: String,
    pub author: String,
    pub user_id: Option<i64>,
    pub link: Option<String>,
    pub content: Option<String>,
}

pub async fn list_years(db: impl PgExecutor<'_>) -> Result<Vec<i16>, CoreError> {
    sqlx::query_scalar!(
        "SELECT DISTINCT EXTRACT(YEAR FROM date)::int2 AS \"year!\" FROM advent_calendar_days ORDER BY 1"
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn exists_between(from: Date, until: Date, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        "SELECT EXISTS(SELECT 1 FROM advent_calendar_days WHERE date >= $1 AND date <= $2) AS \"exists!\"",
        jiff_sqlx::Date::from(from),
        jiff_sqlx::Date::from(until)
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn list_days(year: i32, db: impl PgExecutor<'_>) -> Result<Vec<Day>, CoreError> {
    sqlx::query_as!(
        Day,
        r#"
        SELECT id, date, subject, author, user_id, link, content
        FROM advent_calendar_days
        WHERE
            date >= make_date($1::int, 1, 1)
            AND date < make_date($1::int + 1, 1, 1)
        ORDER BY date
        "#,
        year
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
