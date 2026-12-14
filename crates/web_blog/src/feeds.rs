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

use axum::debug_handler;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use cf_domains::settings::SortThreads;
use cf_domains::threads::{self, Thread};
use cf_domains::visibility::Deleted;
use cf_domains::{AppState, paths as domain_paths};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::thread_queries::base_query;
use crate::views::feeds::{ATOM_CONTENT_TYPE, RSS_CONTENT_TYPE, atom_index_feed, rss_index_feed};
use crate::{blog, helpers};

#[debug_handler]
pub async fn legacy(ctx: Ctx) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    let url = domain_paths::blog_rss_url(&ctx.config, &forum).ok_or(WebError::NotFound)?;

    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &url))
}

#[debug_handler]
pub async fn atom(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let threads = feed_threads(&state, &ctx).await?;
    let xml = atom_index_feed(&ctx, &threads)?;
    let response = ([(header::CONTENT_TYPE, ATOM_CONTENT_TYPE)], xml).into_response();

    Ok(blog::cacheable(&ctx, response, false))
}

#[debug_handler]
pub async fn rss(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let threads = feed_threads(&state, &ctx).await?;
    let xml = rss_index_feed(&ctx, &threads)?;
    let response = ([(header::CONTENT_TYPE, RSS_CONTENT_TYPE)], xml).into_response();

    Ok(blog::cacheable(&ctx, response, false))
}

async fn feed_threads(state: &AppState, ctx: &Ctx) -> Result<Vec<Thread>, WebError> {
    blog::blog_forum(ctx)?;

    let threads = base_query(ctx)
        .deleted(Deleted::Hide)
        .hide_invisible(false)
        .include_archived(false)
        .order(SortThreads::Descending)
        .sticky_on_top(false)
        .limit(threads::DEFAULT_THREADS_LIMIT)
        .with_messages(true)
        .roots_only(true)
        .fetch_all(&state.pool)
        .await?;

    Ok(threads)
}
