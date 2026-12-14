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
use axum::response::{IntoResponse, Response};
use cf_domains::forums::Forum;
use cf_domains::settings::SortThreads;
use cf_domains::tags::{self, Tag};
use cf_domains::visibility::Deleted;
use cf_domains::{AppState, paths as domain_paths, threads};

use crate::blog::{self, Article};
use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::thread_queries::{base_query, visibility};
use crate::view_options::ViewOptions;
use crate::views::subnav::NavLink;

struct TagEntry {
    tag: Tag,
    url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "blog/tags.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: String,
    tags: Vec<TagEntry>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    let mut conn = state.pool.acquire().await?;

    let tags = tags::thread_tags(&visibility(&ctx), &mut conn)
        .await?
        .into_iter()
        .map(|tag| TagEntry {
            url: paths::blog_tag_url(&ctx, &forum, &tag.slug),
            tag,
        })
        .collect();

    let view_all = blog::view_all(&ctx, domain_paths::blog_tags_url(&ctx.config, &forum));

    let response = IndexTpl {
        view_all,
        title: format!("Kategorien – {}", forum.name),
        tags,
        forum,
        ctx: ctx.clone(),
    }
    .into_response();

    Ok(blog::cacheable(&ctx, response, false))
}

#[derive(Template, WebTemplate)]
#[template(path = "blog/tag.html.j2")]
struct ShowTpl {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: String,
    tag: Tag,
    articles: Vec<Article>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path(slug): Path<String>,
) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let tag = tags::get_tag_by_slug(&slug, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT);

    let thread_page = base_query(&ctx)
        .deleted(Deleted::Hide)
        .hide_invisible(false)
        .tag_id(tag.tag_id)
        .order(SortThreads::Descending)
        .sticky_on_top(false)
        .with_messages(true)
        .with_tags(true)
        .fetch_page(page, Some(per_page), &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    if thread_page.threads.is_empty() {
        return Err(WebError::NotFound);
    }

    let articles = thread_page
        .threads
        .iter()
        .filter_map(|thread| blog::preview(&ctx, &forum, thread))
        .collect();

    let base_url = paths::blog_tag_url(&ctx, &forum, &tag.slug);

    let view_all = blog::view_all(&ctx, domain_paths::blog_tag_url(&ctx.config, &forum, &tag.slug));

    let response = ShowTpl {
        view_all,
        title: format!("Kategorie „{}“ – {}", tag.tag_name, forum.name),
        page_links: helpers::pagination(page.unwrap_or(1), thread_page.pages, &base_url, &ctx.url_flags, &[]),
        articles,
        tag,
        forum,
        ctx: ctx.clone(),
    }
    .into_response();

    Ok(blog::cacheable(&ctx, response, false))
}
