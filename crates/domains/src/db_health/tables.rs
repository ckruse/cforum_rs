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
pub struct TableStats {
    pub name: String,
    pub total_bytes: i64,
    pub table_bytes: i64,
    pub index_bytes: i64,
    pub toast_bytes: i64,
    pub live_tuples: i64,
    pub dead_tuples: i64,
    pub mod_since_analyze: i64,
    pub last_vacuum: Option<DateTime>,
    pub last_analyze: Option<DateTime>,
    pub seq_scans: i64,
    pub seq_tuples_read: i64,
    pub index_scans: i64,
    pub xid_age: i64,
}

impl TableStats {
    pub fn dead_ratio(&self) -> Option<f64> {
        let total = self.live_tuples + self.dead_tuples;

        if total == 0 {
            return None;
        }

        Some(self.dead_tuples as f64 / total as f64)
    }
}

#[derive(Debug, Clone)]
pub struct BloatEstimate {
    pub name: String,
    pub bloat_bytes: Option<i64>,
    pub bloat_ratio: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct TupleStats {
    pub table_bytes: i64,
    pub tuple_count: i64,
    pub tuple_bytes: i64,
    pub tuple_percent: f64,
    pub dead_tuple_count: i64,
    pub dead_tuple_bytes: i64,
    pub dead_tuple_percent: f64,
    pub free_bytes: i64,
    pub free_percent: f64,
}

#[derive(Debug, Clone)]
pub struct IndexDensity {
    pub name: String,
    pub method: String,
    pub size_bytes: i64,
    pub avg_leaf_density: Option<f64>,
    pub leaf_fragmentation: Option<f64>,
}

pub async fn tables(db: impl PgExecutor<'_>) -> Result<Vec<TableStats>, CoreError> {
    let tables = sqlx::query_as!(
        TableStats,
        r#"
        SELECT t.relname AS "name!",
               pg_total_relation_size(t.relid) AS "total_bytes!",
               pg_relation_size(t.relid) AS "table_bytes!",
               pg_indexes_size(t.relid) AS "index_bytes!",
               COALESCE(pg_total_relation_size(NULLIF(c.reltoastrelid, 0)), 0) AS "toast_bytes!",
               t.n_live_tup AS "live_tuples!",
               t.n_dead_tup AS "dead_tuples!",
               t.n_mod_since_analyze AS "mod_since_analyze!",
               GREATEST(t.last_vacuum, t.last_autovacuum) AT TIME ZONE 'utc' AS "last_vacuum: DateTime",
               GREATEST(t.last_analyze, t.last_autoanalyze) AT TIME ZONE 'utc' AS "last_analyze: DateTime",
               t.seq_scan AS "seq_scans!",
               t.seq_tup_read AS "seq_tuples_read!",
               COALESCE(t.idx_scan, 0) AS "index_scans!",
               age(c.relfrozenxid)::int8 AS "xid_age!"
        FROM pg_stat_user_tables t
        JOIN pg_class c ON c.oid = t.relid
        WHERE t.schemaname = 'public'
        ORDER BY 2 DESC, 1
        "#
    )
    .fetch_all(db)
    .await?;

    Ok(tables)
}

pub async fn bloat_estimates(db: impl PgExecutor<'_>) -> Result<Vec<BloatEstimate>, CoreError> {
    let estimates = sqlx::query_as!(
        BloatEstimate,
        r#"
        WITH table_stats AS (
          SELECT tbl.relname AS name,
                 tbl.reltuples,
                 tbl.relpages + COALESCE(toast.relpages, 0) AS pages,
                 COALESCE(toast.reltuples, 0) AS toast_tuples,
                 COALESCE(substring(array_to_string(tbl.reloptions, ' ') FROM 'fillfactor=([0-9]+)')::int, 100) AS fillfactor,
                 current_setting('block_size')::int AS block_size,
                 23 + CASE WHEN MAX(COALESCE(s.null_frac, 0)) > 0 THEN (7 + COUNT(s.attname)) / 8 ELSE 0 END AS header_size,
                 SUM((1 - COALESCE(s.null_frac, 0)) * COALESCE(s.avg_width, 0)) AS data_size,
                 BOOL_OR(att.atttypid = 'pg_catalog.name'::regtype)
                   OR COUNT(*) <> COUNT(s.attname)
                   OR tbl.reltuples < 0 AS incomplete
          FROM pg_class tbl
          JOIN pg_attribute att ON att.attrelid = tbl.oid AND att.attnum > 0 AND NOT att.attisdropped
          LEFT JOIN pg_class toast ON toast.oid = tbl.reltoastrelid
          LEFT JOIN pg_stats s ON s.schemaname = 'public'
                              AND s.tablename = tbl.relname
                              AND s.attname = att.attname
                              AND NOT s.inherited
          WHERE tbl.relnamespace = 'public'::regnamespace AND tbl.relkind = 'r'
          GROUP BY tbl.oid, toast.oid
        ),
        tuple_sizes AS (
          SELECT *,
                 4 + header_size + ceil(data_size)::int + 16
                   - CASE WHEN header_size % 8 = 0 THEN 8 ELSE header_size % 8 END
                   - CASE WHEN ceil(data_size)::int % 8 = 0 THEN 8 ELSE ceil(data_size)::int % 8 END AS tuple_size
          FROM table_stats
        ),
        estimates AS (
          SELECT name,
                 pages,
                 block_size,
                 incomplete,
                 ceil(reltuples / ((block_size - 24) * fillfactor / (tuple_size * 100.0)))
                   + ceil(toast_tuples / 4) AS expected_pages
          FROM tuple_sizes
        )
        SELECT name AS "name!",
               (CASE WHEN incomplete THEN NULL ELSE GREATEST(pages - expected_pages, 0) * block_size END)::int8
                 AS bloat_bytes,
               (CASE WHEN incomplete OR pages = 0 THEN NULL ELSE GREATEST(pages - expected_pages, 0) / pages END)::float8
                 AS bloat_ratio
        FROM estimates
        "#
    )
    .fetch_all(db)
    .await?;

    Ok(estimates)
}

pub async fn table_exists(name: &str, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    let exists = sqlx::query_scalar!(
        r#"
        SELECT EXISTS (
          SELECT 1 FROM pg_class
          WHERE relname = $1 AND relnamespace = 'public'::regnamespace AND relkind = 'r'
        ) AS "exists!"
        "#,
        name
    )
    .fetch_one(db)
    .await?;

    Ok(exists)
}

pub async fn tuple_stats(name: &str, db: impl PgExecutor<'_>) -> Result<TupleStats, CoreError> {
    let stats = sqlx::query_as!(
        TupleStats,
        r#"
        SELECT s.table_len AS "table_bytes!",
               s.tuple_count AS "tuple_count!",
               s.tuple_len AS "tuple_bytes!",
               s.tuple_percent AS "tuple_percent!",
               s.dead_tuple_count AS "dead_tuple_count!",
               s.dead_tuple_len AS "dead_tuple_bytes!",
               s.dead_tuple_percent AS "dead_tuple_percent!",
               s.free_space AS "free_bytes!",
               s.free_percent AS "free_percent!"
        FROM pg_class c
        CROSS JOIN LATERAL pgstattuple(c.oid) s
        WHERE c.relname = $1 AND c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'
        "#,
        name
    )
    .fetch_one(db)
    .await?;

    Ok(stats)
}

pub async fn index_densities(table_name: &str, db: impl PgExecutor<'_>) -> Result<Vec<IndexDensity>, CoreError> {
    let densities = sqlx::query_as!(
        IndexDensity,
        r#"
        SELECT i.relname AS "name!",
               am.amname::text AS "method!",
               pg_relation_size(i.oid) AS "size_bytes!",
               NULLIF(s.avg_leaf_density, 'NaN') AS avg_leaf_density,
               NULLIF(s.leaf_fragmentation, 'NaN') AS leaf_fragmentation
        FROM pg_index x
        JOIN pg_class t ON t.oid = x.indrelid
        JOIN pg_class i ON i.oid = x.indexrelid
        JOIN pg_am am ON am.oid = i.relam
        LEFT JOIN LATERAL pgstatindex(CASE WHEN am.amname = 'btree' THEN x.indexrelid END) s ON true
        WHERE t.relname = $1 AND t.relnamespace = 'public'::regnamespace AND t.relkind = 'r'
        ORDER BY 3 DESC, 1
        "#,
        table_name
    )
    .fetch_all(db)
    .await?;

    Ok(densities)
}
