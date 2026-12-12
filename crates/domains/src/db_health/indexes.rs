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
pub struct IndexStats {
    pub table_name: String,
    pub index_name: String,
    pub size_bytes: i64,
    pub scans: i64,
    pub tuples_read: i64,
    pub last_scan: Option<DateTime>,
    pub unique: bool,
    pub primary: bool,
    pub valid: bool,
    pub backs_constraint: bool,
}

impl IndexStats {
    pub fn is_unused(&self) -> bool {
        self.valid && self.scans == 0 && !self.unique && !self.primary && !self.backs_constraint
    }
}

#[derive(Debug, Clone)]
pub struct RedundantIndex {
    pub table_name: String,
    pub index_name: String,
    pub covered_by: String,
    pub size_bytes: i64,
}

pub async fn indexes(db: impl PgExecutor<'_>) -> Result<Vec<IndexStats>, CoreError> {
    let indexes = sqlx::query_as!(
        IndexStats,
        r#"
        SELECT i.relname AS "table_name!",
               i.indexrelname AS "index_name!",
               pg_relation_size(i.indexrelid) AS "size_bytes!",
               i.idx_scan AS "scans!",
               i.idx_tup_read AS "tuples_read!",
               i.last_idx_scan AT TIME ZONE 'utc' AS "last_scan: DateTime",
               x.indisunique AS "unique!",
               x.indisprimary AS "primary!",
               x.indisvalid AS "valid!",
               EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid = i.indexrelid) AS "backs_constraint!"
        FROM pg_stat_user_indexes i
        JOIN pg_index x ON x.indexrelid = i.indexrelid
        WHERE i.schemaname = 'public'
        ORDER BY 3 DESC, 2
        "#
    )
    .fetch_all(db)
    .await?;

    Ok(indexes)
}

pub async fn redundant_indexes(db: impl PgExecutor<'_>) -> Result<Vec<RedundantIndex>, CoreError> {
    let indexes = sqlx::query_as!(
        RedundantIndex,
        r#"
        SELECT t.relname AS "table_name!",
               short.relname AS "index_name!",
               long.relname AS "covered_by!",
               pg_relation_size(a.indexrelid) AS "size_bytes!"
        FROM pg_index a
        JOIN pg_index b ON b.indrelid = a.indrelid AND b.indexrelid <> a.indexrelid
        JOIN pg_class t ON t.oid = a.indrelid
        JOIN pg_class short ON short.oid = a.indexrelid
        JOIN pg_class long ON long.oid = b.indexrelid
        WHERE t.relnamespace = 'public'::regnamespace
          AND NOT a.indisunique
          AND a.indisvalid AND b.indisvalid
          AND a.indpred IS NULL AND b.indpred IS NULL
          AND a.indexprs IS NULL AND b.indexprs IS NULL
          AND short.relam = long.relam
          AND a.indnatts = a.indnkeyatts
          AND a.indnatts <= b.indnkeyatts
          AND (b.indkey::text || ' ') LIKE (a.indkey::text || ' %')
          AND (b.indclass::text || ' ') LIKE (a.indclass::text || ' %')
          AND (a.indnatts < b.indnkeyatts OR b.indisunique OR a.indexrelid > b.indexrelid)
        ORDER BY 4 DESC, 2
        "#
    )
    .fetch_all(db)
    .await?;

    Ok(indexes)
}
