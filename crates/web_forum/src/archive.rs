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
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use cf_domains::page_cache::CachePolicy;
use cf_domains::settings::SortThreads;
use cf_domains::threads::{self, ThreadQuery, archive};
use cf_domains::{AppState, paths as domain_paths};
use jiff::civil::Date;

use crate::error::WebError;
use crate::helpers::{self, MONTH_NAMES, PageLink};
use crate::middlewares::context::Ctx;
use crate::thread_queries::visibility;
use crate::url_flags::UrlFlags;
use crate::view_options::ViewOptions;
use crate::views::archive::{ArchiveYear, archive_years};
use crate::views::subnav::{PageNav, Subnav};
use crate::views::threads::{ThreadListBuilder, ThreadView};
use crate::{page_cache, paths};

#[cfg(test)]
mod tests;

const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

struct Month {
    name: &'static str,
    url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "archive/years.html.j2")]
struct YearsTpl {
    ctx: Ctx,
    title: String,
    years: Vec<ArchiveYear>,
    subnav: Subnav,
}

#[derive(Template, WebTemplate)]
#[template(path = "archive/months.html.j2")]
struct MonthsTpl {
    ctx: Ctx,
    title: String,
    months: Vec<Month>,
    subnav: Subnav,
}

#[derive(Template, WebTemplate)]
#[template(path = "archive/threads.html.j2")]
struct ThreadsTpl<'a> {
    ctx: Ctx,
    title: String,
    threads: Vec<ThreadView<'a>>,
    page_links: Vec<PageLink>,
    subnav: Subnav,
}

#[debug_handler]
pub async fn years(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let vis = visibility(&ctx);
    let months = match archive::range(&vis, &state.pool).await? {
        Some((first, last)) => archive::months(&vis, &archive::months_between(first, last), &state.pool).await?,
        None => vec![],
    };
    let forum = ctx.current_forum.as_deref();

    let years = archive_years(&months, |year, month| {
        link(&ctx, domain_paths::archive_month_url(&ctx.config, forum, year, month))
    });

    let response = YearsTpl {
        ctx: ctx.clone(),
        title: format!("Archiv – {}", ctx.forum_name()),
        years,
        subnav: subnav(&ctx, domain_paths::archive_url(&ctx.config, forum)),
    }
    .into_response();

    Ok(cacheable(&ctx, response))
}

#[debug_handler]
pub async fn months(State(state): State<AppState>, ctx: Ctx, Path(year): Path<String>) -> Result<Response, WebError> {
    let year = parse_year(&year).ok_or(WebError::NotFound)?;
    let first = Date::new(year, 1, 1).map_err(|_| WebError::NotFound)?;
    let last = Date::new(year, 12, 1).map_err(|_| WebError::NotFound)?;
    let found = archive::months(&visibility(&ctx), &archive::months_between(first, last), &state.pool).await?;
    let forum = ctx.current_forum.as_deref();

    let months = found
        .iter()
        .map(|date| {
            let month = month_of(date);

            Month {
                name: MONTH_NAMES[usize::from(month - 1)],
                url: link(&ctx, domain_paths::archive_month_url(&ctx.config, forum, year, month)),
            }
        })
        .collect();

    let response = MonthsTpl {
        ctx: ctx.clone(),
        title: format!("archivierte Beiträge für {year} – {}", ctx.forum_name()),
        months,
        subnav: subnav(&ctx, domain_paths::archive_year_url(&ctx.config, forum, year)),
    }
    .into_response();

    Ok(cacheable(&ctx, response))
}

#[debug_handler]
pub async fn threads(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path((year, month)): Path<(String, String)>,
) -> Result<Response, WebError> {
    let year = parse_year(&year).ok_or(WebError::NotFound)?;
    let month = parse_month(&month).ok_or(WebError::NotFound)?;
    let (from, to) = archive::month_bounds(year, month).ok_or(WebError::NotFound)?;
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT);

    let thread_page = ThreadQuery::new()
        .visibility(visibility(&ctx))
        .created_between(from, to)
        .order(SortThreads::Ascending)
        .sticky_on_top(false)
        .hide_invisible(false)
        .with_tags(true)
        .fetch_page(page, Some(per_page), &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let page = page.unwrap_or(1);
    let base_url = domain_paths::archive_month_url(&ctx.config, ctx.current_forum.as_deref(), year, month);
    let current_url = helpers::page_url(&base_url, &ctx.url_flags, &[], page);

    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let thread_views = thread_page
        .threads
        .iter()
        .filter_map(|thread| builder.thread(thread))
        .collect();

    let response = ThreadsTpl {
        ctx: ctx.clone(),
        title: format!(
            "archivierte Beiträge für {} {year} – {}",
            MONTH_NAMES[usize::from(month - 1)],
            ctx.forum_name()
        ),
        threads: thread_views,
        page_links: helpers::pagination(page, thread_page.pages, &base_url, &ctx.url_flags, &[]),
        subnav: subnav(&ctx, helpers::page_url(&base_url, &UrlFlags::default(), &[], page)),
    }
    .into_response();

    Ok(cacheable(&ctx, response))
}

fn link(ctx: &Ctx, url: String) -> String {
    paths::with_params(&url, &ctx.url_flags, &[])
}

fn subnav(ctx: &Ctx, view_all_base: String) -> Subnav {
    Subnav::build(
        ctx,
        PageNav {
            view_all_base: Some(view_all_base),
            forum_current: false,
            readmode_toggle: None,
            actions: Vec::new(),
            sort_links: Vec::new(),
            thread: None,
            archive: false,
            mark_all_read: None,
            read_toggle: None,
        },
    )
}

fn cacheable(ctx: &Ctx, response: Response) -> Response {
    let policy = CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age: None,
    };

    page_cache::cacheable(ctx, response, policy)
}

fn parse_year(value: &str) -> Option<i16> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    value.parse().ok()
}

fn parse_month(value: &str) -> Option<u8> {
    let index = domain_paths::MONTHS.iter().position(|m| *m == value)?;
    u8::try_from(index + 1).ok()
}

fn month_of(date: &Date) -> u8 {
    date.month().unsigned_abs()
}
