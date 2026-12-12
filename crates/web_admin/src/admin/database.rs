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

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use cf_domains::AppState;
use cf_domains::db_health::{self, QueryOrder};
use serde::Deserialize;

use crate::error::WebError;
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::database::{
    Figure, IndexDensityRow, IndexRow, RedundantIndexRow, SequenceRow, SessionRow, StatementRow, TableRow, WarningItem,
    checkpoint_figures, database_figures, database_nav, index_density_rows, index_rows, optional_date,
    redundant_index_rows, sequence_rows, session_rows, statement_rows, statement_sort_headers, table_rows,
    tuple_figures, wal_figures, warning_items, wraparound_figures,
};
use crate::views::admin::{AdminNavItem, AdminSubnav};
use crate::views::users::SortHeader;

const TOP_STATEMENTS: i64 = 25;

#[derive(Template, WebTemplate)]
#[template(path = "admin/database/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    nav: Vec<AdminNavItem>,
    warnings: Vec<WarningItem>,
    database: Vec<Figure>,
    checkpoints: Vec<Figure>,
    wal: Vec<Figure>,
    wraparound: Vec<Figure>,
    sequences: Vec<SequenceRow>,
    statements_available: bool,
    pgstattuple_available: bool,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let mut conn = state.pool.acquire().await?;
    let stats = db_health::database_stats(&mut *conn).await?;
    let sequences = db_health::sequences(&mut *conn).await?;
    let warnings = db_health::warnings(&mut conn).await?;
    let statements_available = db_health::pg_stat_statements_available(&mut *conn).await?;
    let pgstattuple_available = db_health::pgstattuple_available(&mut *conn).await?;

    Ok(IndexTpl {
        subnav: AdminSubnav::new(&ctx),
        nav: database_nav(&ctx),
        title: "Datenbank",
        warnings: warning_items(&ctx, &warnings),
        database: database_figures(&ctx, &stats),
        checkpoints: checkpoint_figures(&stats),
        wal: wal_figures(&stats),
        wraparound: wraparound_figures(&stats),
        sequences: sequence_rows(&sequences, &warnings),
        statements_available,
        pgstattuple_available,
        ctx,
    })
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/database/tables.html.j2")]
struct TablesTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    nav: Vec<AdminNavItem>,
    tables: Vec<TableRow>,
}

#[debug_handler]
pub async fn tables(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let mut conn = state.pool.acquire().await?;
    let tables = db_health::tables(&mut *conn).await?;
    let estimates = db_health::bloat_estimates(&mut *conn).await?;

    Ok(TablesTpl {
        subnav: AdminSubnav::new(&ctx),
        nav: database_nav(&ctx),
        title: "Datenbank: Tabellen",
        tables: table_rows(&ctx, &tables, &estimates),
        ctx,
    })
}

struct Measurement {
    figures: Vec<Figure>,
    indexes: Vec<IndexDensityRow>,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/database/table.html.j2")]
struct TableTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    nav: Vec<AdminNavItem>,
    measurement: Option<Measurement>,
}

#[debug_handler]
pub async fn table(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(name): Path<String>,
) -> Result<impl IntoResponse, WebError> {
    let mut conn = state.pool.acquire().await?;

    if !db_health::table_exists(&name, &mut *conn).await? {
        return Err(WebError::NotFound);
    }

    let measurement = if db_health::pgstattuple_available(&mut *conn).await? {
        let stats = db_health::tuple_stats(&name, &mut *conn).await?;
        let densities = db_health::index_densities(&name, &mut *conn).await?;

        Some(Measurement {
            figures: tuple_figures(&stats),
            indexes: index_density_rows(&densities),
        })
    } else {
        None
    };

    Ok(TableTpl {
        subnav: AdminSubnav::new(&ctx),
        nav: database_nav(&ctx),
        title: format!("Datenbank: Tabelle {name}"),
        measurement,
        ctx,
    })
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/database/indexes.html.j2")]
struct IndexesTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    nav: Vec<AdminNavItem>,
    stats_reset: String,
    invalid: Vec<IndexRow>,
    unused: Vec<IndexRow>,
    redundant: Vec<RedundantIndexRow>,
    all: Vec<IndexRow>,
}

#[debug_handler]
pub async fn indexes(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let mut conn = state.pool.acquire().await?;
    let indexes = db_health::indexes(&mut *conn).await?;
    let redundant = db_health::redundant_indexes(&mut *conn).await?;
    let stats_reset = db_health::stats_reset(&mut *conn).await?;

    Ok(IndexesTpl {
        subnav: AdminSubnav::new(&ctx),
        nav: database_nav(&ctx),
        title: "Datenbank: Indizes",
        stats_reset: optional_date(&ctx, &stats_reset),
        invalid: index_rows(&ctx, indexes.iter().filter(|index| !index.valid)),
        unused: index_rows(&ctx, indexes.iter().filter(|index| index.is_unused())),
        redundant: redundant_index_rows(&redundant),
        all: index_rows(&ctx, indexes.iter()),
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct QueriesParams {
    #[serde(default)]
    order: QueryOrder,
}

struct Statements {
    stats_reset: String,
    headers: Vec<SortHeader>,
    rows: Vec<StatementRow>,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/database/queries.html.j2")]
struct QueriesTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    nav: Vec<AdminNavItem>,
    statements: Option<Statements>,
}

#[debug_handler]
pub async fn queries(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Query(params): Query<QueriesParams>,
) -> Result<impl IntoResponse, WebError> {
    let mut conn = state.pool.acquire().await?;

    let statements = if db_health::pg_stat_statements_available(&mut *conn).await? {
        let stats_reset = db_health::statements_reset(&mut *conn).await?;
        let statements = db_health::top_statements(params.order, TOP_STATEMENTS, &mut *conn).await?;

        Some(Statements {
            stats_reset: optional_date(&ctx, &stats_reset),
            headers: statement_sort_headers(&ctx, params.order),
            rows: statement_rows(&statements),
        })
    } else {
        None
    };

    Ok(QueriesTpl {
        subnav: AdminSubnav::new(&ctx),
        nav: database_nav(&ctx),
        title: "Datenbank: Queries",
        statements,
        ctx,
    })
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/database/activity.html.j2")]
struct ActivityTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    nav: Vec<AdminNavItem>,
    pool_size: u32,
    pool_idle: usize,
    sessions: Vec<SessionRow>,
}

#[debug_handler]
pub async fn activity(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let sessions = db_health::sessions(&state.pool).await?;

    Ok(ActivityTpl {
        subnav: AdminSubnav::new(&ctx),
        nav: database_nav(&ctx),
        title: "Datenbank: Aktivität",
        pool_size: state.pool.size(),
        pool_idle: state.pool.num_idle(),
        sessions: session_rows(&sessions),
        ctx,
    })
}
