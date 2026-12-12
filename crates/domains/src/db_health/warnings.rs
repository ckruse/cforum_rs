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
use sqlx::PgConnection;

use super::{DatabaseStats, IndexStats, Sequence, Session, TableStats};

const SEQUENCE_FILL_WARNING: f64 = 0.75;
const DEAD_TUPLES_WARNING: f64 = 0.2;
const DEAD_TUPLES_MIN_ROWS: i64 = 10_000;
const LONG_SESSION_MS: f64 = 5.0 * 60.0 * 1000.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Warning {
    InvalidIndex { table_name: String, index_name: String },
    SequenceFilling { name: String, fill_ratio: f64 },
    XidWraparound { age: i64, limit: i64 },
    DeadTuples { table_name: String, dead_ratio: f64 },
    BlockedSession { pid: i32, blocked_by: Vec<i32> },
    IdleInTransaction { pid: i32, duration_ms: f64 },
    LongQuery { pid: i32, duration_ms: f64 },
}

pub async fn warnings(conn: &mut PgConnection) -> Result<Vec<Warning>, CoreError> {
    let stats = super::database_stats(&mut *conn).await?;
    let sequences = super::sequences(&mut *conn).await?;
    let tables = super::tables(&mut *conn).await?;
    let indexes = super::indexes(&mut *conn).await?;
    let sessions = super::sessions(&mut *conn).await?;

    Ok(detect(&stats, &sequences, &tables, &indexes, &sessions))
}

fn detect(
    stats: &DatabaseStats,
    sequences: &[Sequence],
    tables: &[TableStats],
    indexes: &[IndexStats],
    sessions: &[Session],
) -> Vec<Warning> {
    let mut warnings = Vec::new();

    if stats.xid_age > stats.freeze_max_age {
        warnings.push(Warning::XidWraparound {
            age: stats.xid_age,
            limit: stats.freeze_max_age,
        });
    }

    for index in indexes.iter().filter(|index| !index.valid) {
        warnings.push(Warning::InvalidIndex {
            table_name: index.table_name.clone(),
            index_name: index.index_name.clone(),
        });
    }

    for sequence in sequences
        .iter()
        .filter(|sequence| sequence.fill_ratio >= SEQUENCE_FILL_WARNING)
    {
        warnings.push(Warning::SequenceFilling {
            name: sequence.name.clone(),
            fill_ratio: sequence.fill_ratio,
        });
    }

    for table in tables.iter().filter(|table| table.live_tuples >= DEAD_TUPLES_MIN_ROWS) {
        if let Some(dead_ratio) = table.dead_ratio()
            && dead_ratio >= DEAD_TUPLES_WARNING
        {
            warnings.push(Warning::DeadTuples {
                table_name: table.name.clone(),
                dead_ratio,
            });
        }
    }

    for session in sessions {
        if !session.blocked_by.is_empty() {
            warnings.push(Warning::BlockedSession {
                pid: session.pid,
                blocked_by: session.blocked_by.clone(),
            });
        }

        let state = session.state.as_deref();

        if let Some(duration_ms) = session.state_ms
            && state == Some("idle in transaction")
            && duration_ms > LONG_SESSION_MS
        {
            warnings.push(Warning::IdleInTransaction {
                pid: session.pid,
                duration_ms,
            });
        }

        if let Some(duration_ms) = session.query_ms
            && duration_ms > LONG_SESSION_MS
        {
            warnings.push(Warning::LongQuery {
                pid: session.pid,
                duration_ms,
            });
        }
    }

    warnings
}
