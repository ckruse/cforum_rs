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
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::validations::FieldErrors;
use cf_domains::forums::Forum;
use cf_domains::messages::MessageRef;
use cf_domains::moderation_queue::{
    self, DEFAULT_ENTRIES_LIMIT, Entry, EntryWithMessage, Reason, ResolutionAction, ResolveInput,
};
use cf_domains::policies::{ModerateMessage, Policy};
use cf_domains::threads::moderation::offers_no_archive;
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::Moderator;
use crate::middlewares::context::Ctx;
use crate::view_options::ViewOptions;
use crate::views::moderation::{EntryView, entry_view};
use crate::views::subnav::Subnav;

const ALREADY_SOLVED: &str = "Dieser Moderations-Fall wurde bereits geklärt.";

#[derive(Template, WebTemplate)]
#[template(path = "moderation/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    entries: Vec<EntryView>,
    page_links: Vec<PageLink>,
    subnav: Subnav,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Moderator { forums, .. }: Moderator,
) -> Result<impl IntoResponse, WebError> {
    let base_url = domain_paths::moderation_url(&ctx.config);

    list(&state, ctx, &vopts, &forums, false, &base_url, "Moderations-Queue").await
}

#[debug_handler]
pub async fn index_open(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Moderator { forums, .. }: Moderator,
) -> Result<impl IntoResponse, WebError> {
    let base_url = domain_paths::moderation_open_url(&ctx.config);

    list(&state, ctx, &vopts, &forums, true, &base_url, "offene Moderations-Fälle").await
}

async fn list(
    state: &AppState,
    ctx: Ctx,
    vopts: &ViewOptions,
    forums: &[Arc<Forum>],
    only_open: bool,
    base_url: &str,
    title: &'static str,
) -> Result<IndexTpl, WebError> {
    let forum_ids = forums.iter().map(|forum| forum.forum_id).collect::<Vec<_>>();

    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let per_page = ctx.settings.pagination.unwrap_or(DEFAULT_ENTRIES_LIMIT).max(1);

    let mut conn = state.pool.acquire().await?;

    let entry_page = moderation_queue::list_entries(&forum_ids, only_open, page, per_page, ctx.user_id(), &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let current_url = helpers::page_url(base_url, &ctx.url_flags, &[], page);
    let page_links = helpers::pagination(page, entry_page.pages, base_url, &ctx.url_flags, &[]);

    let entries = entry_page
        .entries
        .iter()
        .map(|entry| entry_view(&ctx, entry, &current_url, true))
        .collect();

    Ok(IndexTpl {
        title,
        entries,
        page_links,
        subnav: Subnav::default_for(&ctx),
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct ResolveForm {
    #[serde(default)]
    resolution_action: String,
    #[serde(default, deserialize_with = "detrim::string")]
    resolution: String,
    #[serde(default)]
    reason: String,
    #[serde(default, deserialize_with = "detrim::string")]
    custom_reason: String,
    #[serde(default)]
    no_archive: Vec<String>,
}

impl From<ResolveForm> for ResolveInput {
    fn from(form: ResolveForm) -> Self {
        Self {
            resolution_action: form.resolution_action,
            resolution: form.resolution,
            reason: form.reason,
            custom_reason: form.custom_reason,
            no_archive: form.no_archive.iter().any(|value| value == "yes"),
        }
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "moderation/show.html.j2")]
struct ShowTpl {
    ctx: Ctx,
    title: String,
    entry: EntryView,
    open: bool,
    action_url: String,
    cancel_url: String,
    actions: Vec<ResolutionAction>,
    reasons: [Reason; 5],
    max_length: i64,
    offer_no_archive: bool,
    input: ResolveInput,
    errors: FieldErrors,
}

impl ShowTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

async fn load(
    state: &AppState,
    ctx: &Ctx,
    forums: &[Arc<Forum>],
    entry_id: i64,
) -> Result<(EntryWithMessage, Arc<Forum>), WebError> {
    let mut conn = state.pool.acquire().await?;

    let item = moderation_queue::get_entry_with_message(entry_id, ctx.user_id(), &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let forum = forums
        .iter()
        .find(|forum| forum.forum_id == item.message.message.forum_id)
        .cloned()
        .ok_or(WebError::Forbidden)?;

    Ok((item, forum))
}

fn default_input(entry: &Entry) -> ResolveInput {
    let (reason, custom_reason) = match entry.reason {
        Reason::Custom => ("custom".to_owned(), entry.custom_reason.clone().unwrap_or_default()),
        reason => (reason.as_str().to_owned(), String::new()),
    };

    ResolveInput {
        reason,
        custom_reason,
        ..ResolveInput::default()
    }
}

fn show_page(ctx: Ctx, item: &EntryWithMessage, input: ResolveInput, errors: FieldErrors) -> ShowTpl {
    let entry_url = domain_paths::moderation_entry_url(&ctx.config, item.entry.moderation_queue_entry_id);
    let message = &item.message.message;

    ShowTpl {
        title: format!("Moderations-Fall „{}“ von {}", message.subject, message.author),
        entry: entry_view(&ctx, item, &entry_url, false),
        open: !item.entry.cleared,
        cancel_url: domain_paths::moderation_open_url(&ctx.config),
        action_url: entry_url,
        actions: ResolutionAction::choices(item.message.thread.archived),
        reasons: Reason::PUBLIC,
        max_length: ctx.settings.max_message_length.unwrap_or_default(),
        offer_no_archive: offers_no_archive(&item.message.thread, message),
        input,
        errors,
        ctx,
    }
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    Moderator { forums, .. }: Moderator,
    Path(entry_id): Path<i64>,
) -> Result<impl IntoResponse, WebError> {
    let (item, _) = load(&state, &ctx, &forums, entry_id).await?;
    let input = default_input(&item.entry);

    Ok(show_page(ctx, &item, input, FieldErrors::new()))
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Moderator { user, forums }: Moderator,
    Path(entry_id): Path<i64>,
    Form(form): Form<ResolveForm>,
) -> Result<Response, WebError> {
    let (item, forum) = load(&state, &ctx, &forums, entry_id).await?;
    let entry_url = domain_paths::moderation_entry_url(&ctx.config, entry_id);

    if item.entry.cleared {
        session.insert("flash", ALREADY_SOLVED).await?;
        return Ok(Redirect::to(&entry_url).into_response());
    }

    let mut input = ResolveInput::from(form);
    input.no_archive &= offers_no_archive(&item.message.thread, &item.message.message);

    let max_length = ctx.settings.max_message_length.unwrap_or_default().max(0) as usize;
    let errors = moderation_queue::validate_resolution(&input, item.message.thread.archived, max_length);

    if !errors.is_empty() {
        let page = show_page(ctx, &item, input, errors);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
    }

    if input.action().is_some_and(ResolutionAction::needs_public_reason) {
        ModerateMessage::new(ctx.actor(), &forum, input.public_reason().is_some()).check()?;
    }

    let target = MessageRef {
        forum: &forum,
        thread: &item.message.thread,
        message: &item.message.message,
    };

    let mut conn = state.pool.acquire().await?;

    let Some(effects) = moderation_queue::resolve(&item.entry, &input, target, &user, max_length, &mut conn).await?
    else {
        session.insert("flash", ALREADY_SOLVED).await?;
        return Ok(Redirect::to(&entry_url).into_response());
    };

    effects.apply(&state).await;

    session
        .insert("flash", "Der Moderations-Fall wurde als geklärt markiert.")
        .await?;

    Ok(Redirect::to(&domain_paths::moderation_open_url(&ctx.config)).into_response())
}
