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
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use cf_core::config::Config;
use cf_domains::forums::Forum;
use cf_domains::threads::{Thread, ThreadQuery};
use cf_domains::visibility::Deleted;
use cf_domains::{AppState, paths};

use crate::error::WebError;
use crate::helpers;
use crate::middlewares::context::Ctx;

#[cfg(test)]
mod tests;

#[derive(Template, WebTemplate)]
#[template(path = "url_rewrite/choose_thread.html.j2")]
struct ChooseThread<'a> {
    ctx: Ctx,
    title: &'a str,
    threads: Vec<Thread>,
}

pub async fn message(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(message_id): Path<i64>,
) -> Result<Response, WebError> {
    let thread = rewrite_query(&ctx)
        .message_id(message_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    Ok(helpers::redirect_to_message(&ctx, &thread, message_id, StatusCode::FOUND))
}

pub async fn old_message(
    State(state): State<AppState>,
    ctx: Ctx,
    Path((tid, mid)): Path<(i64, i64)>,
) -> Result<Response, WebError> {
    let threads = rewrite_query(&ctx).tid(tid).fetch_all(&state.pool).await?;

    let mut found = threads
        .into_iter()
        .filter_map(|thread| {
            let message_id = thread.messages.iter().find(|m| m.mid == Some(mid))?.message_id;
            Some((thread, message_id))
        })
        .collect::<Vec<_>>();

    match found.len() {
        0 => Err(WebError::NotFound),
        1 => {
            let (thread, message_id) = found.remove(0);
            Ok(helpers::redirect_to_message(&ctx, &thread, message_id, StatusCode::MOVED_PERMANENTLY))
        }
        _ => Ok(ChooseThread {
            ctx,
            title: "Thread auswählen",
            threads: found.into_iter().map(|(thread, _)| thread).collect(),
        }
        .into_response()),
    }
}

pub async fn thread_feed(
    state: &AppState,
    ctx: &Ctx,
    slug: &str,
    feed_url: fn(&Config, Option<&Forum>, &Thread) -> String,
) -> Result<Response, WebError> {
    let thread = rewrite_query(ctx)
        .slug(slug)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let url = feed_url(&ctx.config, helpers::thread_forum(ctx, &thread), &thread);

    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &url))
}

pub async fn archive(ctx: Ctx) -> Response {
    helpers::redirect(StatusCode::MOVED_PERMANENTLY, &paths::archive_url(&ctx.config, None))
}

pub async fn archive_year(ctx: Ctx, Path(year): Path<String>) -> Result<Response, WebError> {
    let year = parse_year(&year).ok_or(WebError::NotFound)?;
    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &paths::archive_year_url(&ctx.config, None, year)))
}

pub async fn archive_year_part(
    State(state): State<AppState>,
    ctx: Ctx,
    Path((year, part)): Path<(String, String)>,
) -> Result<Response, WebError> {
    let year = parse_year(&year).ok_or(WebError::NotFound)?;

    if part.starts_with('t') {
        return thread(&state, ctx, year, None, &part).await;
    }

    let month = parse_month(&part).ok_or(WebError::NotFound)?;
    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &paths::archive_month_url(&ctx.config, None, year, month)))
}

pub async fn archive_month_thread(
    State(state): State<AppState>,
    ctx: Ctx,
    Path((year, month, part)): Path<(String, String, String)>,
) -> Result<Response, WebError> {
    let year = parse_year(&year).ok_or(WebError::NotFound)?;
    let month = parse_month(&month).ok_or(WebError::NotFound)?;

    thread(&state, ctx, year, Some(month), &part).await
}

async fn thread(state: &AppState, ctx: Ctx, year: i16, month: Option<u8>, part: &str) -> Result<Response, WebError> {
    let tid = parse_tid(part).ok_or(WebError::NotFound)?;
    let threads = rewrite_query(&ctx).tid(tid).fetch_all(&state.pool).await?;
    let mut threads = narrow(threads, year, month);

    match threads.len() {
        0 => Err(WebError::NotFound),
        1 => {
            let thread = threads.remove(0);
            Ok(helpers::redirect_to_message(&ctx, &thread, thread.message_id, StatusCode::MOVED_PERMANENTLY))
        }
        _ => Ok(ChooseThread {
            ctx,
            title: "Thread auswählen",
            threads,
        }
        .into_response()),
    }
}

fn narrow(threads: Vec<Thread>, year: i16, month: Option<u8>) -> Vec<Thread> {
    let (of_year, others): (Vec<_>, Vec<_>) = threads.into_iter().partition(|t| t.created_at.to_jiff().year() == year);

    let threads = if of_year.is_empty() { others } else { of_year };

    let Some(month) = month else {
        return threads;
    };

    let (of_month, others): (Vec<_>, Vec<_>) = threads
        .into_iter()
        .partition(|t| u8::try_from(t.created_at.to_jiff().month()).ok() == Some(month));

    if of_month.is_empty() { others } else { of_month }
}

fn rewrite_query(ctx: &Ctx) -> ThreadQuery {
    ThreadQuery::new()
        .forums(ctx.visible_forums.iter().map(|f| f.forum_id).collect())
        .user_id(ctx.user_id())
        .view_all_forums(ctx.view_all_forum_ids())
        .deleted(Deleted::Hide)
        .hide_invisible(false)
        .with_messages(true)
}

fn parse_year(value: &str) -> Option<i16> {
    let (year, suffix) = match value.split_once('_') {
        Some((year, suffix)) => (year, Some(suffix)),
        None => (value, None),
    };

    if !is_digits(year) || suffix.is_some_and(|s| !is_digits(s)) {
        return None;
    }

    year.parse().ok()
}

fn parse_month(value: &str) -> Option<u8> {
    if !is_digits(value) {
        return None;
    }

    value.parse().ok().filter(|month| (1..=12).contains(month))
}

fn parse_tid(value: &str) -> Option<i64> {
    let tid = value.strip_prefix('t').unwrap_or(value);
    let tid = tid
        .strip_suffix(".html")
        .or_else(|| tid.strip_suffix(".htm"))
        .unwrap_or(tid);

    if !is_digits(tid) {
        return None;
    }

    tid.parse().ok()
}

fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}
