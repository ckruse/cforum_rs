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
use cf_domains::policies::{AnswerMessage, EditArticle, Policy};
use cf_domains::settings::{SortOrder, SortThreads};
use cf_domains::threads::{self, Thread};
use cf_domains::visibility::Deleted;
use cf_domains::{AppState, paths as domain_paths};
use serde::Deserialize;

use crate::blog::{self, Article};
use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::message_targets::shareable;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::thread_queries::base_query;
use crate::view_options::ViewOptions;
use crate::views::message::{NestedList, PostingBuilder};
use crate::views::subnav::NavLink;

#[derive(Template, WebTemplate)]
#[template(path = "blog/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: String,
    articles: Vec<Article>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, vopts: ViewOptions) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT);

    let thread_page = base_query(&ctx)
        .deleted(Deleted::Hide)
        .hide_invisible(false)
        .include_archived(false)
        .order(SortThreads::Descending)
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

    let base_url = paths::blog_url(&ctx, &forum);

    let view_all = blog::view_all(&ctx, domain_paths::blog_url(&ctx.config, &forum));

    let response = IndexTpl {
        view_all,
        title: forum.name.clone(),
        page_links: helpers::pagination(page.unwrap_or(1), thread_page.pages, &base_url, &ctx.url_flags, &[]),
        articles,
        forum,
        ctx: ctx.clone(),
    }
    .into_response();

    Ok(blog::cacheable(&ctx, response, false))
}

#[derive(Debug, Deserialize)]
pub struct ArticleParams {
    year: String,
    month: String,
    day: String,
    slug: String,
}

impl ArticleParams {
    pub fn slug(&self) -> String {
        format!("/{}/{}/{}/{}", self.year, self.month, self.day, self.slug)
    }
}

struct ArticleLink {
    label: &'static str,
    url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "blog/show.html.j2")]
struct ShowTpl<'a> {
    ctx: Ctx,
    forum: Arc<Forum>,
    view_all: Option<NavLink>,
    title: String,
    article: Article,
    archived: bool,
    previous: Option<ArticleLink>,
    next: Option<ArticleLink>,
    comment_url: Option<String>,
    edit_url: Option<String>,
    share_url: Option<String>,
    comments: Option<NestedList<'a>>,
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(params): Path<ArticleParams>,
) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;

    if let Some(month) = blog::numeric_month(&params.month) {
        let path = format!("{}/{month}/{}/{}", params.year, params.day, params.slug);
        let url = blog::blog_path_url(&ctx, &forum, &path);

        return Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &url));
    }

    let thread = base_query(&ctx)
        .slug(params.slug())
        .hide_invisible(false)
        .with_tags(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let article = blog::full(&ctx, &forum, &thread).ok_or(WebError::NotFound)?;
    let previous = neighbour(&state, &ctx, &forum, &thread, Neighbour::Previous).await?;
    let next = neighbour(&state, &ctx, &forum, &thread, Neighbour::Next).await?;

    let tree = thread.tree(SortOrder::Ascending).ok_or(WebError::NotFound)?;
    let root = tree.message;
    let return_to = paths::blog_article_url(&ctx, &forum, &thread);
    let comments = PostingBuilder::new(&ctx, &thread, root, root.message_id, &return_to)
        .with_reduced_controls()
        .answers(&tree);

    let comment_url = if AnswerMessage::new(ctx.actor(), &forum, &thread, root).allowed() {
        Some(paths::blog_message_action_url(&ctx, &forum, &thread, root.message_id, "new"))
    } else {
        None
    };

    let edit_url = if EditArticle::new(ctx.actor(), &forum, &thread, root).allowed() {
        Some(paths::blog_edit_article_url(&ctx, &forum, &thread))
    } else {
        None
    };

    let share_url = if shareable(&forum, root) {
        Some(paths::blog_message_action_url(&ctx, &forum, &thread, root.message_id, "share"))
    } else {
        None
    };

    let view_all_base = if root.deleted && ctx.view_all_in(forum.forum_id) {
        domain_paths::blog_url(&ctx.config, &forum)
    } else {
        domain_paths::blog_article_url(&ctx.config, &forum, &thread)
    };
    let view_all = blog::view_all(&ctx, view_all_base);

    let response = ShowTpl {
        view_all,
        title: format!("{} – {}", article.subject, forum.name),
        archived: thread.archived,
        ctx: ctx.clone(),
        forum: forum.clone(),
        article,
        previous,
        next,
        comment_url,
        edit_url,
        share_url,
        comments,
    }
    .into_response();

    Ok(blog::cacheable(&ctx, response, thread.archived))
}

#[derive(Clone, Copy)]
enum Neighbour {
    Previous,
    Next,
}

async fn neighbour(
    state: &AppState,
    ctx: &Ctx,
    forum: &Forum,
    thread: &Thread,
    which: Neighbour,
) -> Result<Option<ArticleLink>, WebError> {
    let query = base_query(ctx)
        .deleted(Deleted::Hide)
        .hide_invisible(false)
        .sticky_on_top(false)
        .limit(1);

    let (query, label) = match which {
        Neighbour::Previous => (query.created_before(thread).order(SortThreads::Descending), "vorheriger Artikel"),
        Neighbour::Next => (query.created_after(thread).order(SortThreads::Ascending), "nächster Artikel"),
    };

    let found = query.fetch_optional(&state.pool).await?;

    Ok(found.map(|thread| ArticleLink {
        label,
        url: paths::blog_article_url(ctx, forum, &thread),
    }))
}
