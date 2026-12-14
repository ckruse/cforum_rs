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

use std::sync::Arc;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use cf_domains::forums::Forum;
use cf_domains::settings::SortThreads;
use cf_domains::threads::{self, ThreadQuery, archive};
use cf_domains::{AppState, paths as domain_paths};

use crate::blog::{self, Article};
use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::context::Ctx;
use crate::thread_queries::visibility;
use crate::view_options::ViewOptions;
use crate::views::archive::{ArchiveYear, archive_years};
use crate::views::subnav::NavLink;
use crate::{page_cache, paths};

#[derive(Template, WebTemplate)]
#[template(path = "blog/archive.html.j2")]
struct YearsTpl {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: String,
    years: Vec<ArchiveYear>,
}

#[debug_handler]
pub async fn years(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    let vis = visibility(&ctx);

    let months = match archive::range(&vis, &state.pool).await? {
        Some((first, last)) => archive::months(&vis, &archive::months_between(first, last), &state.pool).await?,
        None => vec![],
    };

    let years = archive_years(&months, |year, month| paths::blog_archive_month_url(&ctx, &forum, year, month));
    let view_all = blog::view_all(&ctx, domain_paths::blog_archive_url(&ctx.config, &forum));

    let response = YearsTpl {
        view_all,
        title: format!("Archiv – {}", forum.name),
        years,
        forum,
        ctx: ctx.clone(),
    }
    .into_response();

    Ok(page_cache::cacheable(&ctx, response, page_cache::ARCHIVE_INDEX_POLICY))
}

#[derive(Template, WebTemplate)]
#[template(path = "blog/archive_month.html.j2")]
struct MonthTpl {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: String,
    heading: String,
    articles: Vec<Article>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn month(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path((year, month)): Path<(String, String)>,
) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    let year = domain_paths::parse_year(&year).ok_or(WebError::NotFound)?;

    if let Some(name) = blog::numeric_month(&month) {
        let url = blog::blog_path_url(&ctx, &forum, &format!("{year}/{name}"));
        return Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &url));
    }

    let month = domain_paths::parse_month(&month).ok_or(WebError::NotFound)?;
    let (from, to) = archive::month_bounds(year, month).ok_or(WebError::NotFound)?;

    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT);

    let thread_page = ThreadQuery::new()
        .visibility(visibility(&ctx))
        .hide_invisible(false)
        .created_between(from, to)
        .order(SortThreads::Ascending)
        .sticky_on_top(false)
        .with_messages(true)
        .with_tags(true)
        .fetch_page(page, Some(per_page), &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let articles = thread_page
        .threads
        .iter()
        .filter_map(|thread| blog::preview(&ctx, &forum, thread))
        .collect();

    let base_url = paths::blog_archive_month_url(&ctx, &forum, year, month);
    let heading = format!("Archiv: {} {year}", blog::month_name(month));
    let view_all = blog::view_all(&ctx, domain_paths::blog_archive_month_url(&ctx.config, &forum, year, month));

    let response = MonthTpl {
        view_all,
        title: format!("{heading} – {}", forum.name),
        heading,
        page_links: helpers::pagination(page.unwrap_or(1), thread_page.pages, &base_url, &ctx.url_flags, &[]),
        articles,
        forum,
        ctx: ctx.clone(),
    }
    .into_response();

    Ok(page_cache::cacheable(&ctx, response, page_cache::ARCHIVE_INDEX_POLICY))
}
