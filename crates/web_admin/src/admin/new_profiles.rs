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
use axum::response::IntoResponse;
use cf_domains::{AppState, accounts, paths as domain_paths, profiles};

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::view_options::ViewOptions;
use crate::views::admin::{AdminSubnav, NewProfileRow, new_profile_rows};

const NEW_PROFILES_PER_PAGE: i64 = 50;

#[derive(Template, WebTemplate)]
#[template(path = "admin/new_profiles/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    public_after_days: i64,
    total: i64,
    rows: Vec<NewProfileRow>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    _: Admin,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);

    let mut conn = state.pool.acquire().await?;
    let profiles = accounts::list_new_profiles(page, NEW_PROFILES_PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let page_links = helpers::pagination(
        page,
        profiles.pages,
        &domain_paths::admin_new_profiles_url(&ctx.config),
        &ctx.url_flags,
        &[],
    );

    Ok(IndexTpl {
        title: "Neue Profile",
        subnav: AdminSubnav::new(&ctx),
        public_after_days: profiles::PUBLIC_AFTER_DAYS,
        total: profiles.total,
        rows: new_profile_rows(profiles.profiles),
        page_links,
        ctx,
    })
}
