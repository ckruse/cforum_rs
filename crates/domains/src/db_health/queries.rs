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
use serde::Deserialize;
use sqlx::PgExecutor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryOrder {
    #[default]
    Total,
    Mean,
    Calls,
}

impl QueryOrder {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Total => "total",
            Self::Mean => "mean",
            Self::Calls => "calls",
        }
    }
}

#[derive(Debug, Clone)]
pub struct StatementStats {
    pub query: String,
    pub calls: i64,
    pub total_ms: f64,
    pub mean_ms: f64,
    pub max_ms: f64,
    pub rows: i64,
    pub hit_ratio: Option<f64>,
    pub temp_blocks_written: i64,
}

pub async fn top_statements(
    order: QueryOrder,
    limit: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<StatementStats>, CoreError> {
    let statements = sqlx::query_as!(
        StatementStats,
        r#"
        SELECT s.query AS "query!",
               s.calls AS "calls!",
               s.total_exec_time AS "total_ms!",
               s.mean_exec_time AS "mean_ms!",
               s.max_exec_time AS "max_ms!",
               s.rows AS "rows!",
               s.shared_blks_hit::float8 / NULLIF(s.shared_blks_hit + s.shared_blks_read, 0) AS hit_ratio,
               s.temp_blks_written AS "temp_blocks_written!"
        FROM pg_stat_statements s
        JOIN pg_database d ON d.oid = s.dbid
        WHERE d.datname = current_database()
        ORDER BY CASE $1::text
                   WHEN 'calls' THEN s.calls::float8
                   WHEN 'mean' THEN s.mean_exec_time
                   ELSE s.total_exec_time
                 END DESC
        LIMIT $2
        "#,
        order.as_str(),
        limit
    )
    .fetch_all(db)
    .await?;

    Ok(statements)
}

pub async fn statements_reset(db: impl PgExecutor<'_>) -> Result<Option<DateTime>, CoreError> {
    let reset = sqlx::query_scalar!(
        r#"SELECT stats_reset AT TIME ZONE 'utc' AS "stats_reset: DateTime" FROM pg_stat_statements_info"#
    )
    .fetch_one(db)
    .await?;

    Ok(reset)
}
