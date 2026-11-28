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

use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use cf_domains::accounts::{self, Moderator};
use cf_domains::page_cache::CachePolicy;
use cf_domains::{AppState, badges, cites};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::page_cache;
use crate::views::help::{self as views, HelpBadgeGroup};
use crate::views::users::Month;

const CITE_MONTHS: i32 = 12;
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Template, WebTemplate)]
#[template(path = "help/index.html.j2")]
pub struct HelpTpl {
    ctx: Ctx,
    title: &'static str,
    moderators: Vec<Moderator>,
    badge_groups: Vec<HelpBadgeGroup>,
    cite_months: Vec<Month>,
    chart_description: String,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;

    let moderators = accounts::list_moderators(&mut *conn).await?;
    let badge_groups = badges::list_badge_groups(&mut *conn).await?;
    let cite_counts = cites::monthly_counts(CITE_MONTHS, &mut *conn).await?;

    let cite_months = views::last_months(&cite_counts, CITE_MONTHS);

    let response = HelpTpl {
        title: "Hilfe & Unterstützung",
        moderators,
        badge_groups: views::badge_groups(&ctx, badge_groups),
        chart_description: views::chart_description(&cite_months),
        cite_months,
        ctx: ctx.clone(),
    }
    .into_response();

    let policy = CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age: None,
    };

    Ok(page_cache::cacheable(&ctx, response, policy))
}
