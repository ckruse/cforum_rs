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

use axum::debug_handler;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use cf_domains::AppState;
use cf_domains::page_cache::CachePolicy;
use cf_domains::settings::SortThreads;
use cf_domains::threads::{Thread, ThreadPage};
use cf_domains::visibility::Deleted;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::page_cache;
use crate::thread_queries::{base_query, list_forum_ids};
use crate::views::feeds::{atom_index_feed, atom_thread_feed, rss_index_feed, rss_thread_feed};

const ATOM_CONTENT_TYPE: &str = "application/atom+xml; charset=utf-8";
const RSS_CONTENT_TYPE: &str = "application/rss+xml; charset=utf-8";
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const ARCHIVED_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[debug_handler]
pub async fn atom_index(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let thread_page = feed_threads(&state, &ctx).await?;
    let xml = atom_index_feed(&ctx, &thread_page.threads)?;
    let response = ([(header::CONTENT_TYPE, ATOM_CONTENT_TYPE)], xml).into_response();

    Ok(page_cache::cacheable(&ctx, response, index_cache_policy()))
}

#[debug_handler]
pub async fn rss_index(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let thread_page = feed_threads(&state, &ctx).await?;
    let xml = rss_index_feed(&ctx, &thread_page.threads)?;
    let response = ([(header::CONTENT_TYPE, RSS_CONTENT_TYPE)], xml).into_response();

    Ok(page_cache::cacheable(&ctx, response, index_cache_policy()))
}

#[debug_handler]
pub async fn atom_show(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(thread_id): Path<i64>,
) -> Result<Response, WebError> {
    let thread = feed_thread(&state, &ctx, thread_id).await?;
    let xml = atom_thread_feed(&ctx, &thread)?;
    let response = ([(header::CONTENT_TYPE, ATOM_CONTENT_TYPE)], xml).into_response();

    Ok(page_cache::cacheable(&ctx, response, thread_cache_policy(&thread)))
}

#[debug_handler]
pub async fn rss_show(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(thread_id): Path<i64>,
) -> Result<Response, WebError> {
    let thread = feed_thread(&state, &ctx, thread_id).await?;
    let xml = rss_thread_feed(&ctx, &thread)?;
    let response = ([(header::CONTENT_TYPE, RSS_CONTENT_TYPE)], xml).into_response();

    Ok(page_cache::cacheable(&ctx, response, thread_cache_policy(&thread)))
}

async fn feed_threads(state: &AppState, ctx: &Ctx) -> Result<ThreadPage, WebError> {
    base_query(ctx)
        .forums(list_forum_ids(ctx))
        .deleted(Deleted::Hide)
        .include_archived(false)
        .order(SortThreads::Descending)
        .with_messages(true)
        .fetch_page(None, None, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

async fn feed_thread(state: &AppState, ctx: &Ctx, thread_id: i64) -> Result<Thread, WebError> {
    base_query(ctx)
        .deleted(Deleted::Hide)
        .thread_id(thread_id)
        .hide_invisible(false)
        .with_messages(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

fn index_cache_policy() -> CachePolicy {
    CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age: None,
    }
}

fn thread_cache_policy(thread: &Thread) -> CachePolicy {
    let max_age = if thread.archived { Some(ARCHIVED_MAX_AGE) } else { None };

    CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age,
    }
}
