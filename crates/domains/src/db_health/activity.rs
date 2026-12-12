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
use sqlx::PgExecutor;

#[derive(Debug, Clone)]
pub struct Session {
    pub pid: i32,
    pub user_name: Option<String>,
    pub application_name: String,
    pub state: Option<String>,
    pub wait_event_type: Option<String>,
    pub wait_event: Option<String>,
    pub state_ms: Option<f64>,
    pub transaction_ms: Option<f64>,
    pub query_ms: Option<f64>,
    pub blocked_by: Vec<i32>,
    pub query: String,
}

pub async fn sessions(db: impl PgExecutor<'_>) -> Result<Vec<Session>, CoreError> {
    let sessions = sqlx::query_as!(
        Session,
        r#"
        SELECT a.pid AS "pid!",
               a.usename::text AS user_name,
               COALESCE(a.application_name, '') AS "application_name!",
               a.state,
               a.wait_event_type,
               a.wait_event,
               EXTRACT(EPOCH FROM now() - a.state_change)::float8 * 1000 AS state_ms,
               EXTRACT(EPOCH FROM now() - a.xact_start)::float8 * 1000 AS transaction_ms,
               CASE WHEN a.state = 'active' THEN EXTRACT(EPOCH FROM now() - a.query_start)::float8 * 1000 END
                 AS query_ms,
               pg_blocking_pids(a.pid) AS "blocked_by!",
               COALESCE(a.query, '') AS "query!"
        FROM pg_stat_activity a
        WHERE a.datname = current_database()
          AND a.backend_type = 'client backend'
          AND a.pid <> pg_backend_pid()
        ORDER BY a.xact_start NULLS LAST, a.pid
        "#
    )
    .fetch_all(db)
    .await?;

    Ok(sessions)
}
