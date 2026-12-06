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
use cf_domains::messages::{self, MarkedList};
use cf_domains::{AppState, paths as domain_paths, tags, threads};
use cf_web_base::form::Form;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::search_filter::{ListSearchParams, TERM, list_filter};
use crate::thread_queries::visibility;
use crate::view_options::ViewOptions;
use crate::views::subnav::Subnav;
use crate::views::threads::ThreadListBuilder;

struct ListTexts {
    title: &'static str,
    heading_id: &'static str,
    no_match: &'static str,
    empty: &'static str,
}

fn texts(list: MarkedList) -> ListTexts {
    match list {
        MarkedList::Interesting => ListTexts {
            title: "interessante Beiträge",
            heading_id: "interesting-title",
            no_match: "Keine interessanten Beiträge passen zu Ihrer Suche.",
            empty: "Sie haben bisher keine Beiträge als interessant markiert.",
        },
        MarkedList::Subscribed => ListTexts {
            title: "abonnierte Beiträge",
            heading_id: "subscriptions-title",
            no_match: "Keine abonnierten Beiträge passen zu Ihrer Suche.",
            empty: "Sie haben bisher keine Beiträge abonniert.",
        },
    }
}

fn base_url(ctx: &Ctx, list: MarkedList) -> String {
    match list {
        MarkedList::Interesting => domain_paths::interesting_url(&ctx.config),
        MarkedList::Subscribed => domain_paths::subscriptions_url(&ctx.config),
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "messages/marked.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    texts: ListTexts,
    search_action: String,
    headers: Vec<String>,
    page_links: Vec<PageLink>,
    subnav: Subnav,
    term: String,
}

#[debug_handler]
pub async fn interesting(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    CurrentUser(user): CurrentUser,
    Form(params): Form<ListSearchParams>,
) -> Result<impl IntoResponse, WebError> {
    list(&state, ctx, &vopts, user.user_id, params, MarkedList::Interesting).await
}

#[debug_handler]
pub async fn subscriptions(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    CurrentUser(user): CurrentUser,
    Form(params): Form<ListSearchParams>,
) -> Result<impl IntoResponse, WebError> {
    list(&state, ctx, &vopts, user.user_id, params, MarkedList::Subscribed).await
}

async fn list(
    state: &AppState,
    ctx: Ctx,
    vopts: &ViewOptions,
    user_id: i64,
    params: ListSearchParams,
    list: MarkedList,
) -> Result<IndexTpl, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT).max(1);

    let term = params.term.trim().to_owned();
    let filter = list_filter(state, &ctx, &term);

    let mut conn = state.pool.acquire().await?;

    let mut marked =
        messages::marked_messages(list, user_id, &visibility(&ctx), filter.as_ref(), page, per_page, &mut conn)
            .await?
            .ok_or(WebError::NotFound)?;

    let message_ids = marked
        .messages
        .iter()
        .map(|entry| entry.message.message_id)
        .collect::<Vec<_>>();

    let mut message_tags = tags::list_for_messages(&message_ids, &mut *conn).await?;

    for entry in &mut marked.messages {
        entry.message.tags = message_tags.remove(&entry.message.message_id).unwrap_or_default();
    }

    let base_url = base_url(&ctx, list);
    let search_term = if term.is_empty() { None } else { Some(term.as_str()) };
    let search_params = [(TERM, search_term)];
    let current_url = helpers::page_url(&base_url, &ctx.url_flags, &search_params, page);

    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let headers = marked
        .messages
        .iter()
        .map(|entry| {
            builder
                .message_header(&entry.thread, &entry.message, true)
                .with_heading_level(2)
                .to_string()
        })
        .collect();

    let texts = texts(list);

    Ok(IndexTpl {
        title: texts.title,
        texts,
        page_links: helpers::pagination(page, marked.pages, &base_url, &ctx.url_flags, &search_params),
        search_action: base_url,
        headers,
        subnav: Subnav::default_for(&ctx),
        term,
        ctx,
    })
}
