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

use std::collections::HashMap;

use cf_domains::db_health::{
    BloatEstimate, DatabaseStats, IndexDensity, IndexStats, QueryOrder, RedundantIndex, Sequence, Session,
    StatementStats, TableStats, TupleStats, Warning,
};
use cf_domains::paths as domain_paths;
use jiff_sqlx::DateTime;

use super::{AdminNavItem, url_path};
use crate::middlewares::context::Ctx;
use crate::views::users::SortHeader;
use crate::{helpers, paths};

const MISSING: &str = "–";

#[derive(Debug)]
pub struct Figure {
    pub label: &'static str,
    pub value: String,
    pub note: String,
}

fn figure(label: &'static str, value: String) -> Figure {
    figure_with_note(label, value, String::new())
}

fn figure_with_note(label: &'static str, value: String, note: String) -> Figure {
    Figure { label, value, note }
}

pub fn optional_date(ctx: &Ctx, value: &Option<DateTime>) -> String {
    match value {
        Some(value) => helpers::format_date(value, ctx.settings.date_format_index.as_deref()),
        None => "nie".to_owned(),
    }
}

fn optional(value: Option<String>) -> String {
    value.unwrap_or_else(|| MISSING.to_owned())
}

pub fn database_nav(ctx: &Ctx) -> Vec<AdminNavItem> {
    let config = &ctx.config;

    [
        ("Übersicht", domain_paths::admin_database_url(config)),
        ("Tabellen", domain_paths::admin_database_tables_url(config)),
        ("Indizes", domain_paths::admin_database_indexes_url(config)),
        ("Queries", domain_paths::admin_database_queries_url(config)),
        ("Aktivität", domain_paths::admin_database_activity_url(config)),
    ]
    .into_iter()
    .map(|(label, url)| {
        let current = url_path(&url) == ctx.original_path;

        AdminNavItem { label, url, current }
    })
    .collect()
}

#[derive(Debug)]
pub struct WarningItem {
    pub text: String,
    pub url: String,
}

pub fn warning_items(ctx: &Ctx, warnings: &[Warning]) -> Vec<WarningItem> {
    let config = &ctx.config;

    warnings
        .iter()
        .map(|warning| match warning {
            Warning::InvalidIndex { table_name, index_name } => WarningItem {
                text: format!("Index {index_name} auf {table_name} ist ungültig."),
                url: domain_paths::admin_database_indexes_url(config),
            },
            Warning::SequenceFilling { name, fill_ratio } => WarningItem {
                text: format!("Sequenz {name} ist zu {} ausgeschöpft.", helpers::percent(*fill_ratio)),
                url: format!("{}#database-sequences-title", domain_paths::admin_database_url(config)),
            },
            Warning::XidWraparound { age, limit } => WarningItem {
                text: format!(
                    "Transaktions-ID-Alter {} liegt über autovacuum_freeze_max_age ({}).",
                    helpers::number(age),
                    helpers::number(limit)
                ),
                url: format!("{}#database-wraparound-title", domain_paths::admin_database_url(config)),
            },
            Warning::DeadTuples { table_name, dead_ratio } => WarningItem {
                text: format!("Tabelle {table_name} besteht zu {} aus toten Tupeln.", helpers::percent(*dead_ratio)),
                url: domain_paths::admin_database_table_url(config, table_name),
            },
            Warning::BlockedSession { pid, blocked_by } => WarningItem {
                text: format!("Session {pid} wird blockiert von {}.", pids(blocked_by)),
                url: domain_paths::admin_database_activity_url(config),
            },
            Warning::IdleInTransaction { pid, duration_ms } => WarningItem {
                text: format!("Session {pid} ist seit {} „idle in transaction“.", helpers::milliseconds(*duration_ms)),
                url: domain_paths::admin_database_activity_url(config),
            },
            Warning::LongQuery { pid, duration_ms } => WarningItem {
                text: format!("Query in Session {pid} läuft seit {}.", helpers::milliseconds(*duration_ms)),
                url: domain_paths::admin_database_activity_url(config),
            },
        })
        .collect()
}

fn pids(pids: &[i32]) -> String {
    pids.iter().map(i32::to_string).collect::<Vec<_>>().join(", ")
}

pub fn database_figures(ctx: &Ctx, stats: &DatabaseStats) -> Vec<Figure> {
    vec![
        figure("Größe", helpers::byte_size(stats.size_bytes)),
        figure("Statistik zurückgesetzt", optional_date(ctx, &stats.stats_reset)),
        figure("Cache-Hit-Ratio", optional(stats.cache_hit_ratio.map(helpers::percent))),
        figure("Commits", helpers::number(&stats.commits)),
        figure("Rollbacks", helpers::number(&stats.rollbacks)),
        figure("Deadlocks", helpers::number(&stats.deadlocks)),
        figure("Konflikte", helpers::number(&stats.conflicts)),
        figure("Temp-Files", helpers::number(&stats.temp_files)),
        figure("Temp-Bytes", helpers::byte_size(stats.temp_bytes)),
    ]
}

pub fn checkpoint_figures(stats: &DatabaseStats) -> Vec<Figure> {
    vec![
        figure("Zeitgesteuert", helpers::number(&stats.checkpoints_timed)),
        figure("Angefordert", helpers::number(&stats.checkpoints_requested)),
        figure("Geschriebene Buffer", helpers::number(&stats.checkpoint_buffers_written)),
        figure("Schreibzeit", helpers::milliseconds(stats.checkpoint_write_ms)),
        figure("Sync-Zeit", helpers::milliseconds(stats.checkpoint_sync_ms)),
    ]
}

pub fn wal_figures(stats: &DatabaseStats) -> Vec<Figure> {
    vec![
        figure("Records", helpers::number(&stats.wal_records)),
        figure("Full-Page-Images", helpers::number(&stats.wal_full_page_images)),
        figure("Volumen", helpers::byte_size(stats.wal_bytes)),
        figure("Buffer voll", helpers::number(&stats.wal_buffers_full)),
    ]
}

pub fn wraparound_figures(stats: &DatabaseStats) -> Vec<Figure> {
    vec![
        figure_with_note(
            "Transaktions-ID-Alter",
            helpers::percent(stats.xid_age as f64 / stats.freeze_max_age as f64),
            format!("{} von {}", helpers::number(&stats.xid_age), helpers::number(&stats.freeze_max_age)),
        ),
        figure_with_note(
            "Multixact-Alter",
            helpers::percent(stats.mxid_age as f64 / stats.multixact_freeze_max_age as f64),
            format!("{} von {}", helpers::number(&stats.mxid_age), helpers::number(&stats.multixact_freeze_max_age)),
        ),
    ]
}

#[derive(Debug)]
pub struct SequenceRow {
    pub name: String,
    pub data_type: String,
    pub last_value: String,
    pub max_value: String,
    pub fill: String,
    pub warning: bool,
}

pub fn sequence_rows(sequences: &[Sequence], warnings: &[Warning]) -> Vec<SequenceRow> {
    sequences
        .iter()
        .map(|sequence| SequenceRow {
            name: sequence.name.clone(),
            data_type: sequence.data_type.clone(),
            last_value: optional(sequence.last_value.map(|value| helpers::number(&value))),
            max_value: helpers::number(&sequence.max_value),
            fill: helpers::percent(sequence.fill_ratio),
            warning: warnings
                .iter()
                .any(|warning| matches!(warning, Warning::SequenceFilling { name, .. } if *name == sequence.name)),
        })
        .collect()
}

#[derive(Debug)]
pub struct TableRow {
    pub name: String,
    pub url: String,
    pub total: String,
    pub table: String,
    pub indexes: String,
    pub toast: String,
    pub live_tuples: String,
    pub dead_tuples: String,
    pub dead_ratio: String,
    pub mod_since_analyze: String,
    pub last_vacuum: String,
    pub last_analyze: String,
    pub seq_scans: String,
    pub seq_tuples_read: String,
    pub index_scans: String,
    pub xid_age: String,
    pub bloat: String,
}

pub fn table_rows(ctx: &Ctx, tables: &[TableStats], estimates: &[BloatEstimate]) -> Vec<TableRow> {
    let estimates: HashMap<&str, &BloatEstimate> = estimates
        .iter()
        .map(|estimate| (estimate.name.as_str(), estimate))
        .collect();

    tables
        .iter()
        .map(|table| TableRow {
            name: table.name.clone(),
            url: domain_paths::admin_database_table_url(&ctx.config, &table.name),
            total: helpers::byte_size(table.total_bytes),
            table: helpers::byte_size(table.table_bytes),
            indexes: helpers::byte_size(table.index_bytes),
            toast: helpers::byte_size(table.toast_bytes),
            live_tuples: helpers::number(&table.live_tuples),
            dead_tuples: helpers::number(&table.dead_tuples),
            dead_ratio: optional(table.dead_ratio().map(helpers::percent)),
            mod_since_analyze: helpers::number(&table.mod_since_analyze),
            last_vacuum: optional_date(ctx, &table.last_vacuum),
            last_analyze: optional_date(ctx, &table.last_analyze),
            seq_scans: helpers::number(&table.seq_scans),
            seq_tuples_read: helpers::number(&table.seq_tuples_read),
            index_scans: helpers::number(&table.index_scans),
            xid_age: helpers::number(&table.xid_age),
            bloat: optional(estimates.get(table.name.as_str()).copied().and_then(bloat)),
        })
        .collect()
}

fn bloat(estimate: &BloatEstimate) -> Option<String> {
    let bytes = estimate.bloat_bytes?;
    let ratio = estimate.bloat_ratio?;

    Some(format!("{} ({})", helpers::byte_size(bytes), helpers::percent(ratio)))
}

pub fn tuple_figures(stats: &TupleStats) -> Vec<Figure> {
    vec![
        figure("Größe", helpers::byte_size(stats.table_bytes)),
        figure("Lebende Tupel", helpers::number(&stats.tuple_count)),
        figure(
            "Platz lebender Tupel",
            format!("{} ({} %)", helpers::byte_size(stats.tuple_bytes), percent_value(stats.tuple_percent)),
        ),
        figure("Tote Tupel", helpers::number(&stats.dead_tuple_count)),
        figure(
            "Platz toter Tupel",
            format!("{} ({} %)", helpers::byte_size(stats.dead_tuple_bytes), percent_value(stats.dead_tuple_percent)),
        ),
        figure(
            "Freier Platz",
            format!("{} ({} %)", helpers::byte_size(stats.free_bytes), percent_value(stats.free_percent)),
        ),
    ]
}

fn percent_value(value: f64) -> String {
    format!("{value:.1}").replace('.', ",")
}

#[derive(Debug)]
pub struct IndexDensityRow {
    pub name: String,
    pub method: String,
    pub size: String,
    pub density: String,
    pub fragmentation: String,
}

pub fn index_density_rows(densities: &[IndexDensity]) -> Vec<IndexDensityRow> {
    densities
        .iter()
        .map(|index| IndexDensityRow {
            name: index.name.clone(),
            method: index.method.clone(),
            size: helpers::byte_size(index.size_bytes),
            density: density_value(index, index.avg_leaf_density),
            fragmentation: density_value(index, index.leaf_fragmentation),
        })
        .collect()
}

fn density_value(index: &IndexDensity, value: Option<f64>) -> String {
    if index.method != "btree" {
        return "nicht messbar".to_owned();
    }

    optional(value.map(|value| format!("{} %", percent_value(value))))
}

#[derive(Debug)]
pub struct IndexRow {
    pub table_name: String,
    pub table_url: String,
    pub index_name: String,
    pub size: String,
    pub scans: String,
    pub tuples_read: String,
    pub last_scan: String,
    pub kind: String,
}

pub fn index_rows<'a>(ctx: &Ctx, indexes: impl Iterator<Item = &'a IndexStats>) -> Vec<IndexRow> {
    indexes
        .map(|index| IndexRow {
            table_name: index.table_name.clone(),
            table_url: domain_paths::admin_database_table_url(&ctx.config, &index.table_name),
            index_name: index.index_name.clone(),
            size: helpers::byte_size(index.size_bytes),
            scans: helpers::number(&index.scans),
            tuples_read: helpers::number(&index.tuples_read),
            last_scan: optional_date(ctx, &index.last_scan),
            kind: index_kind(index),
        })
        .collect()
}

fn index_kind(index: &IndexStats) -> String {
    let mut kinds = Vec::new();

    if index.primary {
        kinds.push("Primärschlüssel");
    } else if index.unique {
        kinds.push("unique");
    }

    if index.backs_constraint && !index.primary {
        kinds.push("Constraint");
    }

    if !index.valid {
        kinds.push("ungültig");
    }

    kinds.join(", ")
}

#[derive(Debug)]
pub struct RedundantIndexRow {
    pub table_name: String,
    pub index_name: String,
    pub covered_by: String,
    pub size: String,
}

pub fn redundant_index_rows(indexes: &[RedundantIndex]) -> Vec<RedundantIndexRow> {
    indexes
        .iter()
        .map(|index| RedundantIndexRow {
            table_name: index.table_name.clone(),
            index_name: index.index_name.clone(),
            covered_by: index.covered_by.clone(),
            size: helpers::byte_size(index.size_bytes),
        })
        .collect()
}

#[derive(Debug)]
pub struct StatementRow {
    pub query: String,
    pub summary: String,
    pub calls: String,
    pub total: String,
    pub mean: String,
    pub max: String,
    pub rows: String,
    pub hit_ratio: String,
    pub temp_blocks_written: String,
}

const QUERY_SUMMARY_LENGTH: usize = 80;

fn summary(query: &str) -> String {
    let collapsed = query.split_whitespace().collect::<Vec<_>>().join(" ");

    if collapsed.chars().count() <= QUERY_SUMMARY_LENGTH {
        return collapsed;
    }

    let mut short: String = collapsed.chars().take(QUERY_SUMMARY_LENGTH).collect();
    short.push('…');
    short
}

pub fn statement_rows(statements: &[StatementStats]) -> Vec<StatementRow> {
    statements
        .iter()
        .map(|statement| StatementRow {
            query: statement.query.clone(),
            summary: summary(&statement.query),
            calls: helpers::number(&statement.calls),
            total: helpers::milliseconds(statement.total_ms),
            mean: helpers::milliseconds(statement.mean_ms),
            max: helpers::milliseconds(statement.max_ms),
            rows: helpers::number(&statement.rows),
            hit_ratio: optional(statement.hit_ratio.map(helpers::percent)),
            temp_blocks_written: helpers::number(&statement.temp_blocks_written),
        })
        .collect()
}

const STATEMENT_COLUMNS: [(QueryOrder, &str); 3] = [
    (QueryOrder::Calls, "Aufrufe"),
    (QueryOrder::Total, "Gesamtzeit"),
    (QueryOrder::Mean, "Mittelwert"),
];

pub fn statement_sort_headers(ctx: &Ctx, current: QueryOrder) -> Vec<SortHeader> {
    let base_url = domain_paths::admin_database_queries_url(&ctx.config);

    STATEMENT_COLUMNS
        .iter()
        .map(|&(order, label)| {
            let active = order == current;

            SortHeader {
                label,
                url: paths::with_params(&base_url, &ctx.url_flags, &[("order", Some(order.as_str()))]),
                numeric: true,
                aria_sort: if active { Some("descending") } else { None },
                state: if active { Some("absteigend sortiert") } else { None },
            }
        })
        .collect()
}

#[derive(Debug)]
pub struct SessionRow {
    pub pid: i32,
    pub user_name: String,
    pub application_name: String,
    pub state: String,
    pub wait_event: String,
    pub transaction: String,
    pub query_duration: String,
    pub blocked_by: String,
    pub query: String,
    pub summary: String,
    pub blocked: bool,
}

pub fn session_rows(sessions: &[Session]) -> Vec<SessionRow> {
    sessions
        .iter()
        .map(|session| SessionRow {
            pid: session.pid,
            user_name: optional(session.user_name.clone()),
            application_name: if session.application_name.is_empty() {
                MISSING.to_owned()
            } else {
                session.application_name.clone()
            },
            state: session_state(session),
            wait_event: optional(wait_event(session)),
            transaction: optional(session.transaction_ms.map(helpers::milliseconds)),
            query_duration: optional(session.query_ms.map(helpers::milliseconds)),
            blocked_by: optional(if session.blocked_by.is_empty() {
                None
            } else {
                Some(pids(&session.blocked_by))
            }),
            query: session.query.clone(),
            summary: summary(&session.query),
            blocked: !session.blocked_by.is_empty(),
        })
        .collect()
}

fn session_state(session: &Session) -> String {
    let state = optional(session.state.clone());

    match session.state_ms {
        Some(ms) => format!("{state} (seit {})", helpers::milliseconds(ms)),
        None => state,
    }
}

fn wait_event(session: &Session) -> Option<String> {
    match (&session.wait_event_type, &session.wait_event) {
        (Some(kind), Some(event)) => Some(format!("{kind}: {event}")),
        (Some(kind), None) => Some(kind.clone()),
        (None, Some(event)) => Some(event.clone()),
        (None, None) => None,
    }
}
