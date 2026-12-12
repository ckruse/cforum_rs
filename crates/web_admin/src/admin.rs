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
use axum::extract::State;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::time;
use cf_domains::auditing::{self, AuditFilter};
use cf_domains::effects::Effects;
use cf_domains::{AppState, accounts, admin, db_health, paths as domain_paths};
use cf_web_base::form::Form;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::{AdminSubnav, AuditRow, Card, audit_rows};

pub mod advent;
pub mod audit;
pub mod badge_groups;
pub mod badges;
pub mod database;
pub mod events;
pub mod forums;
pub mod groups;
pub mod images;
pub mod new_profiles;
pub mod redirections;
pub mod search_sections;
pub mod settings;
pub mod users;

const RECENT_AUDIT_ENTRIES: i64 = 10;

#[derive(Template, WebTemplate)]
#[template(path = "admin/portal.html.j2")]
struct PortalTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    people: Vec<Card>,
    structure: Vec<Card>,
    system: Vec<Card>,
    jobs_waiting: String,
    jobs_failed: String,
    has_failed_jobs: bool,
    audit_rows: Vec<AuditRow>,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/confirm_page_cache.html.j2")]
struct ConfirmPageCacheTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let mut conn = state.pool.acquire().await?;
    let overview = admin::overview(time::utc_midnight(time::today()), &mut *conn).await?;
    let new_profiles = accounts::count_new_profiles(&mut *conn).await?;
    let entries = auditing::list_audit_entries(&AuditFilter::default(), RECENT_AUDIT_ENTRIES, 0, &mut *conn).await?;
    let db_warnings = db_health::warnings(&mut conn).await?;
    let config = &ctx.config;

    let people = vec![
        Card::new(
            domain_paths::admin_users_url(config),
            "Benutzer",
            overview.users,
            format!("{} unbestätigt", helpers::number(&overview.unconfirmed_users)),
        ),
        Card::new(domain_paths::admin_new_profiles_url(config), "Neue Profile", new_profiles, "noch nicht öffentlich"),
        Card::new(domain_paths::admin_badges_url(config), "Medaillen", overview.badges, ""),
        Card::new(domain_paths::admin_images_url(config), "Bilder", overview.images, ""),
    ];

    let structure = vec![
        Card::new(domain_paths::admin_forums_url(config), "Foren", overview.forums, ""),
        Card::new(domain_paths::admin_groups_url(config), "Gruppen", overview.groups, ""),
        Card::new(domain_paths::admin_search_sections_url(config), "Suchbereiche", overview.search_sections, ""),
        Card::new(domain_paths::admin_redirections_url(config), "Weiterleitungen", overview.redirections, ""),
        Card::new(domain_paths::admin_events_url(config), "Termine", overview.events, ""),
        Card::new(domain_paths::admin_advent_url(config), "Adventskalender", overview.advent_years, "Jahrgänge"),
    ];

    let system = vec![
        Card::new(domain_paths::admin_audit_url(config), "Audit-Log", overview.audit_today, "Einträge heute"),
        Card::new(domain_paths::admin_database_url(config), "Datenbank", db_warnings.len() as i64, "Warnungen"),
    ];

    Ok(PortalTpl {
        subnav: AdminSubnav::new(&ctx),
        audit_rows: audit_rows(&ctx, &entries),
        title: "Administration",
        people,
        structure,
        system,
        jobs_waiting: helpers::number(&overview.jobs_waiting),
        jobs_failed: helpers::number(&overview.jobs_failed),
        has_failed_jobs: overview.jobs_failed > 0,
        ctx,
    })
}

#[debug_handler]
pub async fn reset_page_cache(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    session: Session,
    Form(data): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    if !data.confirmed() {
        return Ok(ConfirmPageCacheTpl {
            subnav: AdminSubnav::new(&ctx),
            title: "Seiten-Cache leeren?",
            ctx,
        }
        .into_response());
    }

    Effects::new().all_pages().apply(&state).await;
    session.insert("flash", "Der Seiten-Cache wurde geleert.").await?;

    Ok(Redirect::to(&format!("{}#main-content", domain_paths::admin_url(&state.config))).into_response())
}
