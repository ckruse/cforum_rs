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

use std::marker::PhantomData;
use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::response::Response;
use cf_core::validations::FieldErrors;
use cf_domains::effects::Effects;
use cf_domains::forums::Forum;
use cf_domains::notifications::MESSAGE_NOTIFICATION_TYPES;
use cf_domains::policies::{CreateThread, ModerateForum, Policy};
use cf_domains::settings::{OpenClose, SortOrder, SortThreads};
use cf_domains::threads::{Thread, ThreadQuery, tree};
use cf_domains::{AppState, media, messages, notifications, paths as domain_paths};
use sqlx::PgPool;
use tower_sessions::Session;

use super::{ForumChoice, LiveList, MoveForm, MoveTpl, NewTpl};
use crate::error::WebError;
use crate::helpers::{self, writable_forums};
use crate::message_input::MessageInput;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::middlewares::thread_slug::ThreadSlug;
use crate::paths;
use crate::return_url::return_url;
use crate::thread_queries::{base_query, list_forum_ids};
use crate::view_options::{ViewOptions, order_str};
use crate::views::posting_form::{Authorship, PostingFormFields, PostingLimits};

pub trait ThreadCheck {
    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread) -> Result<(), WebError>;
}

pub struct Personal;
pub struct Moderate;

impl ThreadCheck for Personal {
    fn check(_ctx: &Ctx, _forum: &Forum, thread: &Thread) -> Result<(), WebError> {
        if thread.archived {
            return Err(WebError::Forbidden);
        }

        Ok(())
    }
}

impl ThreadCheck for Moderate {
    fn check(ctx: &Ctx, forum: &Forum, _thread: &Thread) -> Result<(), WebError> {
        ModerateForum::new(ctx.actor(), forum).check()?;

        Ok(())
    }
}

pub type PersonalThreadAction = ThreadAction<Personal>;
pub type ModerateThreadAction = ThreadAction<Moderate>;

pub struct ThreadAction<C> {
    pub ctx: Ctx,
    pub pool: PgPool,
    pub session: Session,
    pub headers: HeaderMap,
    pub user_id: i64,
    pub thread: Thread,
    pub forum: Forum,
    check: PhantomData<C>,
}

impl<C> ThreadAction<C> {
    pub async fn redirect(&self, flash: &str, return_to: Option<&str>) -> Result<Response, WebError> {
        let anchor = format!("t{}", self.thread.thread_id);
        let fallback = paths::forum_url(&self.ctx, self.ctx.current_forum.as_deref());
        let url =
            return_url(&self.ctx.config, &self.ctx.visible_forums, &self.headers, return_to, &fallback, Some(&anchor));

        helpers::flash_or_json(&self.session, &self.headers, flash, &url).await
    }
}

impl<C: ThreadCheck> FromRequestParts<AppState> for ThreadAction<C> {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let CurrentUser(current_user) = CurrentUser::from_request_parts(parts, state).await?;
        let ctx = Ctx::from_request_parts(parts, state).await?;
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|(_, msg)| WebError::Internal(msg.to_owned()))?;
        let ThreadSlug(slug) = ThreadSlug::from_request_parts(parts, state).await?;

        let thread = base_query(&ctx)
            .slug(slug)
            .hide_invisible(false)
            .with_messages(true)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        let forum = helpers::thread_forum(&ctx, &thread).ok_or(WebError::NotFound)?.clone();
        C::check(&ctx, &forum, &thread)?;

        Ok(Self {
            headers: parts.headers.clone(),
            pool: state.pool.clone(),
            user_id: current_user.user_id,
            ctx,
            session,
            thread,
            forum,
            check: PhantomData,
        })
    }
}

pub fn auto_open_state(ctx: &Ctx, thread: &Thread) -> OpenClose {
    let settings = &ctx.settings;
    let all_read = thread
        .tree(settings.sort_messages.unwrap_or(SortOrder::Ascending))
        .is_some_and(|t| t.all_read());

    let open =
        tree::is_open(None, settings.open_close_default, settings.open_close_close_when_read == Some(true), all_read);

    if open { OpenClose::Open } else { OpenClose::Closed }
}

pub fn check_create_access(ctx: &Ctx) -> Result<(), WebError> {
    match ctx.current_forum.as_deref() {
        Some(forum) => Ok(CreateThread::new(ctx.actor(), forum).check()?),
        None if writable_forums(ctx).is_empty() => Err(WebError::Forbidden),
        None => Ok(()),
    }
}

pub fn target_forum(ctx: &Ctx, forum_id: Option<i64>) -> Option<Arc<Forum>> {
    match &ctx.current_forum {
        Some(forum) => Some(forum.clone()),
        None => writable_forums(ctx)
            .into_iter()
            .find(|forum| Some(forum.forum_id) == forum_id),
    }
}

pub fn list_query(ctx: &Ctx, unread: bool, unanswered: bool, order: Option<SortThreads>) -> ThreadQuery {
    let signed_in = ctx.current_user.is_some();
    let hide_read_setting = ctx.settings.hide_read_threads.unwrap_or_default();

    base_query(ctx)
        .forums(list_forum_ids(ctx))
        .include_archived(false)
        .hide_read(signed_in && (unread || (hide_read_setting && !ctx.url_flags.show_read)))
        .unanswered(unanswered)
        .order(order.unwrap_or(SortThreads::NewestFirst))
        .with_tags(true)
}

pub fn list_base_url(ctx: &Ctx, unanswered: bool) -> String {
    if unanswered {
        domain_paths::unanswered_url(&ctx.config, ctx.current_forum.as_deref())
    } else {
        domain_paths::forum_url(&ctx.config, ctx.current_forum.as_deref())
    }
}

pub fn live_list(
    ctx: &Ctx,
    vopts: &ViewOptions,
    order: Option<SortThreads>,
    unread: bool,
    unanswered: bool,
    page: i64,
) -> LiveList {
    let topic = match ctx.current_forum.as_deref() {
        Some(forum) => format!("forum:{}", forum.forum_id),
        None => "forum:all".to_owned(),
    };

    let order = order.unwrap_or(SortThreads::NewestFirst);
    let entry_base = domain_paths::thread_entry_url(&ctx.config, ctx.current_forum.as_deref(), ":id");
    let entry = helpers::page_url(
        &entry_base,
        &ctx.url_flags,
        &[
            ("unread", if unread { Some("yes") } else { None }),
            ("unanswered", if unanswered { Some("yes") } else { None }),
            ("order", vopts.order_from_query().map(order_str)),
        ],
        page,
    );

    let insert = if page > 1 {
        "none"
    } else if order == SortThreads::Ascending {
        "bottom"
    } else {
        "top"
    };

    LiveList {
        topic,
        entry,
        insert,
        move_up: order == SortThreads::NewestFirst,
    }
}

pub async fn mark_shown_read(
    state: &AppState,
    ctx: &Ctx,
    user_id: i64,
    thread: &Thread,
    message_ids: &[i64],
) -> Result<(), WebError> {
    let newly_read = messages::mark_messages_read(message_ids, user_id, &state.pool).await?;

    let deleted = if ctx.settings.delete_read_notifications == Some(true) {
        notifications::delete_for_objects(user_id, message_ids, &MESSAGE_NOTIFICATION_TYPES, &state.pool).await?
    } else {
        0
    };

    let mut effects = Effects::new();

    if !newly_read.is_empty() || deleted > 0 {
        effects = effects.counts_changed(user_id);
    }

    if !newly_read.is_empty() {
        effects = effects.thread_read(user_id, thread);
    }

    effects.apply(state).await;

    Ok(())
}

pub fn move_targets(action: &ModerateThreadAction) -> Vec<Arc<Forum>> {
    action
        .ctx
        .moderated_forums
        .iter()
        .filter(|forum| forum.forum_id != action.thread.forum_id && forum.r#type == action.forum.r#type)
        .cloned()
        .collect()
}

pub fn move_page(action: &ModerateThreadAction, input: MoveForm, errors: FieldErrors) -> MoveTpl {
    let subject = action.thread.root().map(|m| m.subject.as_str()).unwrap_or_default();

    MoveTpl {
        title: format!("Thread „{subject}“ verschieben"),
        action_url: paths::thread_action_url(
            &action.ctx.config,
            &action.ctx.url_flags,
            Some(&action.forum),
            &action.thread,
            "move",
        ),
        cancel_url: paths::message_url(&action.ctx, Some(&action.forum), &action.thread, action.thread.message_id),
        forums: move_targets(action),
        ctx: action.ctx.clone(),
        input,
        errors,
    }
}

pub fn new_thread_form(
    ctx: Ctx,
    form_data: MessageInput,
    errors: FieldErrors,
    unknown_tags: Vec<String>,
    preview: Option<String>,
) -> NewTpl {
    let forums = if ctx.current_forum.is_some() {
        Vec::new()
    } else {
        writable_forums(&ctx)
            .into_iter()
            .map(|forum| ForumChoice {
                limits: PostingLimits::new(&ctx.settings_for(&forum)),
                forum,
            })
            .collect()
    };

    let limits = new_thread_limits(&ctx, &forums, form_data.forum_id);

    NewTpl {
        title: "neuen Thread erstellen",
        posting: PostingFormFields::with_limits(
            limits,
            media::max_upload_bytes(&ctx.settings),
            Authorship::New(&ctx),
            form_data,
            errors,
            unknown_tags,
            preview,
        ),
        cancel_url: paths::forum_url(&ctx, ctx.current_forum.as_deref()),
        forums,
        ctx,
    }
}

fn new_thread_limits(ctx: &Ctx, forums: &[ForumChoice], forum_id: Option<i64>) -> PostingLimits {
    if ctx.current_forum.is_some() {
        return PostingLimits::new(&ctx.settings);
    }

    if let Some(choice) = forums.iter().find(|choice| forum_id == Some(choice.forum.forum_id)) {
        return choice.limits;
    }

    let limits = forums.iter().map(|choice| choice.limits).collect::<Vec<_>>();
    PostingLimits::loosest(&limits).unwrap_or_else(|| PostingLimits::new(&ctx.settings))
}
