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

#[derive(Debug, Clone)]
pub struct DatabaseStats {
    pub size_bytes: i64,
    pub stats_reset: Option<DateTime>,
    pub cache_hit_ratio: Option<f64>,
    pub commits: i64,
    pub rollbacks: i64,
    pub deadlocks: i64,
    pub conflicts: i64,
    pub temp_files: i64,
    pub temp_bytes: i64,
    pub xid_age: i64,
    pub mxid_age: i64,
    pub freeze_max_age: i64,
    pub multixact_freeze_max_age: i64,
    pub checkpoints_timed: i64,
    pub checkpoints_requested: i64,
    pub checkpoint_buffers_written: i64,
    pub checkpoint_write_ms: f64,
    pub checkpoint_sync_ms: f64,
    pub wal_records: i64,
    pub wal_full_page_images: i64,
    pub wal_bytes: i64,
    pub wal_buffers_full: i64,
}

#[derive(Debug, Clone)]
pub struct Sequence {
    pub name: String,
    pub data_type: String,
    pub last_value: Option<i64>,
    pub max_value: i64,
    pub fill_ratio: f64,
}

pub async fn database_stats(db: impl PgExecutor<'_>) -> Result<DatabaseStats, CoreError> {
    let stats = sqlx::query_as!(
        DatabaseStats,
        r#"
        SELECT pg_database_size(d.oid) AS "size_bytes!",
               s.stats_reset AT TIME ZONE 'utc' AS "stats_reset: DateTime",
               s.blks_hit::float8 / NULLIF(s.blks_hit + s.blks_read, 0) AS cache_hit_ratio,
               s.xact_commit AS "commits!",
               s.xact_rollback AS "rollbacks!",
               s.deadlocks AS "deadlocks!",
               s.conflicts AS "conflicts!",
               s.temp_files AS "temp_files!",
               s.temp_bytes AS "temp_bytes!",
               age(d.datfrozenxid)::int8 AS "xid_age!",
               mxid_age(d.datminmxid)::int8 AS "mxid_age!",
               current_setting('autovacuum_freeze_max_age')::int8 AS "freeze_max_age!",
               current_setting('autovacuum_multixact_freeze_max_age')::int8 AS "multixact_freeze_max_age!",
               c.num_timed AS "checkpoints_timed!",
               c.num_requested AS "checkpoints_requested!",
               c.buffers_written AS "checkpoint_buffers_written!",
               c.write_time AS "checkpoint_write_ms!",
               c.sync_time AS "checkpoint_sync_ms!",
               w.wal_records AS "wal_records!",
               w.wal_fpi AS "wal_full_page_images!",
               w.wal_bytes::int8 AS "wal_bytes!",
               w.wal_buffers_full AS "wal_buffers_full!"
        FROM pg_database d
        JOIN pg_stat_database s ON s.datid = d.oid
        CROSS JOIN pg_stat_checkpointer c
        CROSS JOIN pg_stat_wal w
        WHERE d.datname = current_database()
        "#
    )
    .fetch_one(db)
    .await?;

    Ok(stats)
}

pub async fn stats_reset(db: impl PgExecutor<'_>) -> Result<Option<DateTime>, CoreError> {
    let reset = sqlx::query_scalar!(
        r#"
        SELECT stats_reset AT TIME ZONE 'utc' AS "stats_reset: DateTime"
        FROM pg_stat_database
        WHERE datname = current_database()
        "#
    )
    .fetch_one(db)
    .await?;

    Ok(reset)
}

pub async fn sequences(db: impl PgExecutor<'_>) -> Result<Vec<Sequence>, CoreError> {
    let sequences = sqlx::query_as!(
        Sequence,
        r#"
        SELECT sequencename AS "name!",
               data_type::text AS "data_type!",
               last_value,
               max_value AS "max_value!",
               COALESCE(last_value, 0)::float8 / max_value AS "fill_ratio!"
        FROM pg_sequences
        WHERE schemaname = 'public'
        ORDER BY 5 DESC, 1
        "#
    )
    .fetch_all(db)
    .await?;

    Ok(sequences)
}

pub async fn pg_stat_statements_available(db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    let available = sqlx::query_scalar!(
        r#"
        SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_stat_statements')
               AND current_setting('shared_preload_libraries') LIKE '%pg_stat_statements%' AS "available!"
        "#
    )
    .fetch_one(db)
    .await?;

    Ok(available)
}

pub async fn pgstattuple_available(db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    let available = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pgstattuple') AS "available!""#
    )
    .fetch_one(db)
    .await?;

    Ok(available)
}
