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
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use cf_domains::badges::{Badge, Holder, ListedBadge};
use cf_domains::{AppState, badges};

use crate::error::WebError;
use crate::helpers;
use crate::middlewares::context::Ctx;
use crate::views::badges::description_html;

#[derive(Debug, Template, WebTemplate)]
#[template(path = "badges/index.html.j2")]
pub struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    badges: Vec<ListedBadge>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<impl IntoResponse, WebError> {
    let badges = badges::list_badges(&state.pool).await?;

    Ok(IndexTpl {
        ctx,
        title: "Medaillen",
        badges,
    })
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "badges/show.html.j2")]
pub struct ShowTpl {
    ctx: Ctx,
    title: String,
    badge: Badge,
    description: Option<String>,
    holders: Vec<Holder>,
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, Path(slug): Path<String>) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;

    let badge = badges::get_badge_by_slug(&slug, &mut *conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let holders = badges::list_holders(badge.badge_id, &mut *conn).await?;

    Ok(ShowTpl {
        title: format!("Medaille „{}“", badge.name),
        description: description_html(&ctx, &badge),
        ctx,
        badge,
        holders,
    }
    .into_response())
}
