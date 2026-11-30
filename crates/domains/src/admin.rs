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
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

#[derive(Debug, Clone, Copy)]
pub struct Overview {
    pub users: i64,
    pub unconfirmed_users: i64,
    pub badges: i64,
    pub images: i64,
    pub forums: i64,
    pub groups: i64,
    pub search_sections: i64,
    pub redirections: i64,
    pub events: i64,
    pub advent_years: i64,
    pub audit_today: i64,
    pub jobs_waiting: i64,
    pub jobs_failed: i64,
}

pub async fn overview(today: DateTime, db: impl PgExecutor<'_>) -> Result<Overview, CoreError> {
    let overview = sqlx::query_as!(
        Overview,
        r#"
        SELECT (SELECT COUNT(*) FROM users) AS "users!",
               (SELECT COUNT(*) FROM users WHERE confirmed_at IS NULL) AS "unconfirmed_users!",
               (SELECT COUNT(*) FROM badges) AS "badges!",
               (SELECT COUNT(*) FROM media) AS "images!",
               (SELECT COUNT(*) FROM forums WHERE NOT in_deletion) AS "forums!",
               (SELECT COUNT(*) FROM groups) AS "groups!",
               (SELECT COUNT(*) FROM search_sections WHERE NOT in_deletion) AS "search_sections!",
               (SELECT COUNT(*) FROM redirections) AS "redirections!",
               (SELECT COUNT(*) FROM events) AS "events!",
               (SELECT COUNT(DISTINCT EXTRACT(YEAR FROM date)) FROM advent_calendar_days) AS "advent_years!",
               (SELECT COUNT(*) FROM auditing WHERE created_at >= $1) AS "audit_today!",
               (SELECT COUNT(*) FROM jobs WHERE status IN ('pending', 'running')) AS "jobs_waiting!",
               (SELECT COUNT(*) FROM jobs WHERE status = 'failed') AS "jobs_failed!"
        "#,
        today as DateTime
    )
    .fetch_one(db)
    .await?;

    Ok(overview)
}
