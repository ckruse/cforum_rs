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
use cf_domains::AppState;
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::messages::{Message, MessageRef};
use cf_domains::policies::{
    AcceptMessage, AnswerMessage, EditMessage, ModerateForum, Policy, RetagMessage, VoteMessage, VoteType,
};
use cf_domains::settings::Options;
use cf_domains::threads::Thread;
use cf_domains::visibility::Deleted;
use sqlx::PgPool;
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::middlewares::thread_slug::{MessageId, ThreadSlug};
use crate::return_url::{return_target, with_anchor};
use crate::thread_queries::base_query;
use crate::{helpers, paths};

pub trait TargetCheck {
    const REQUIRE_LOGIN: bool;
    const WITH_TAGS: bool;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError>;
}

pub struct Answer;
pub struct Retag;
pub struct Edit;
pub struct Versions;
pub struct Moderate;
pub struct Flag;
pub struct Split;
pub struct ModerateOpen;
pub struct DeleteVersion;
pub struct Upvote;
pub struct Downvote;
pub struct Accept;
pub struct Share;

impl TargetCheck for Answer {
    const REQUIRE_LOGIN: bool = false;
    const WITH_TAGS: bool = true;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        AnswerMessage::new(ctx.actor(), forum, thread, message).check()?;

        Ok(())
    }
}

impl TargetCheck for Retag {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = true;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        RetagMessage::new(ctx.actor(), forum, thread, message, &ctx.settings_for(forum)).check()?;

        Ok(())
    }
}

impl TargetCheck for Edit {
    const REQUIRE_LOGIN: bool = false;
    const WITH_TAGS: bool = true;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        EditMessage::new(ctx.actor(), forum, thread, message, &ctx.settings_for(forum)).check()?;

        Ok(())
    }
}

impl TargetCheck for Versions {
    const REQUIRE_LOGIN: bool = false;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, forum: &Forum, _thread: &Thread, message: &Message) -> Result<(), WebError> {
        if message.deleted && !ctx.view_all_in(forum.forum_id) {
            return Err(WebError::NotFound);
        }

        Ok(())
    }
}

impl TargetCheck for Moderate {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, forum: &Forum, _thread: &Thread, _message: &Message) -> Result<(), WebError> {
        ModerateForum::new(ctx.actor(), forum).check()?;

        Ok(())
    }
}

impl TargetCheck for ModerateOpen {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, _message: &Message) -> Result<(), WebError> {
        ModerateForum::new(ctx.actor(), forum).check()?;

        if thread.archived {
            return Err(WebError::Forbidden);
        }

        Ok(())
    }
}

impl TargetCheck for DeleteVersion {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, _forum: &Forum, _thread: &Thread, _message: &Message) -> Result<(), WebError> {
        if !ctx.actor().admin() {
            return Err(WebError::Forbidden);
        }

        Ok(())
    }
}

impl TargetCheck for Split {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = true;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        if message.parent_id.is_none() {
            return Err(WebError::NotFound);
        }

        ModerateForum::new(ctx.actor(), forum).check()?;

        if thread.archived {
            return Err(WebError::Forbidden);
        }

        Ok(())
    }
}

impl TargetCheck for Flag {
    const REQUIRE_LOGIN: bool = false;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        if message.deleted && !ctx.view_all_in(forum.forum_id) {
            return Err(WebError::NotFound);
        }

        if thread.archived {
            return Err(WebError::Forbidden);
        }

        Ok(())
    }
}

impl TargetCheck for Upvote {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        VoteMessage::new(ctx.actor(), forum, thread, message, VoteType::Up).check()?;

        Ok(())
    }
}

impl TargetCheck for Downvote {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        VoteMessage::new(ctx.actor(), forum, thread, message, VoteType::Down).check()?;

        Ok(())
    }
}

impl TargetCheck for Accept {
    const REQUIRE_LOGIN: bool = true;
    const WITH_TAGS: bool = false;

    fn check(ctx: &Ctx, forum: &Forum, thread: &Thread, message: &Message) -> Result<(), WebError> {
        AcceptMessage::new(ctx.actor(), forum, thread, message).check()?;

        Ok(())
    }
}

impl TargetCheck for Share {
    const REQUIRE_LOGIN: bool = false;
    const WITH_TAGS: bool = false;

    fn check(_ctx: &Ctx, forum: &Forum, _thread: &Thread, message: &Message) -> Result<(), WebError> {
        if !shareable(forum, message) {
            return Err(WebError::NotFound);
        }

        Ok(())
    }
}

pub fn shareable(forum: &Forum, message: &Message) -> bool {
    !message.deleted && !message.draft && forum.guest_access != AccessLevel::None
}

pub type AnswerTarget = MessageTarget<Answer>;
pub type RetagTarget = MessageTarget<Retag>;
pub type UpvoteTarget = MessageTarget<Upvote>;
pub type DownvoteTarget = MessageTarget<Downvote>;
pub type AcceptTarget = MessageTarget<Accept>;
pub type EditTarget = MessageTarget<Edit>;
pub type VersionsTarget = MessageTarget<Versions>;
pub type ModerateTarget = MessageTarget<Moderate>;
pub type ModerateOpenTarget = MessageTarget<ModerateOpen>;
pub type FlagTarget = MessageTarget<Flag>;
pub type SplitTarget = MessageTarget<Split>;
pub type DeleteVersionTarget = MessageTarget<DeleteVersion>;
pub type ShareTarget = MessageTarget<Share>;

pub struct MessageTarget<C> {
    pub ctx: Ctx,
    pub thread: Thread,
    pub forum: Forum,
    pub settings: Arc<Options>,
    pub mid: i64,
    message: Message,
    check: PhantomData<C>,
}

impl<C> MessageTarget<C> {
    pub fn message(&self) -> &Message {
        &self.message
    }

    pub fn message_ref(&self) -> MessageRef<'_> {
        MessageRef {
            forum: &self.forum,
            thread: &self.thread,
            message: self.message(),
        }
    }

    pub fn action_url(&self, action: &str) -> String {
        if self.ctx.is_blog {
            return paths::blog_message_action_url(&self.ctx, &self.forum, &self.thread, self.mid, action);
        }

        paths::message_action_url(
            &self.ctx.config,
            &self.ctx.url_flags,
            Some(&self.forum),
            &self.thread,
            self.mid,
            action,
        )
    }

    pub fn message_url(&self) -> String {
        if self.ctx.is_blog {
            return paths::blog_comment_url(&self.ctx, &self.forum, &self.thread, self.mid);
        }

        paths::message_url(&self.ctx, Some(&self.forum), &self.thread, self.mid)
    }

    pub fn back_url(&self, headers: &HeaderMap, return_to: Option<&str>) -> String {
        back_url(&self.ctx, headers, &self.thread, self.mid, return_to)
    }

    pub fn url_without_message(&self) -> String {
        if self.ctx.view_all_in(self.forum.forum_id) {
            return self.message_url();
        }

        match (self.message().parent_id, self.ctx.is_blog) {
            (Some(parent_id), true) => paths::blog_comment_url(&self.ctx, &self.forum, &self.thread, parent_id),
            (Some(parent_id), false) => paths::message_url(&self.ctx, Some(&self.forum), &self.thread, parent_id),
            (None, true) => paths::blog_url(&self.ctx, &self.forum),
            (None, false) => paths::forum_url(&self.ctx, Some(&self.forum)),
        }
    }
}

impl<C: TargetCheck> FromRequestParts<AppState> for MessageTarget<C> {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        if C::REQUIRE_LOGIN {
            CurrentUser::from_request_parts(parts, state).await?;
        }

        let ctx = Ctx::from_request_parts(parts, state).await?;
        let ThreadSlug(slug) = ThreadSlug::from_request_parts(parts, state).await?;
        let MessageId(mid) = MessageId::from_request_parts(parts, state).await?;

        let thread = base_query(&ctx)
            .slug(slug)
            .message_id(mid)
            .hide_invisible(false)
            .with_messages(true)
            .with_tags(C::WITH_TAGS)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        let forum = helpers::thread_forum(&ctx, &thread).ok_or(WebError::NotFound)?.clone();
        let message = thread
            .messages
            .iter()
            .find(|m| m.message_id == mid)
            .ok_or(WebError::NotFound)?;

        C::check(&ctx, &forum, &thread, message)?;

        let message = message.clone();
        let settings = ctx.settings_for(&forum);

        Ok(Self {
            ctx,
            thread,
            forum,
            settings,
            mid,
            message,
            check: PhantomData,
        })
    }
}

pub trait ActionKind {
    const DELETED: Deleted;
}

pub struct Add;
pub struct Remove;

impl ActionKind for Add {
    const DELETED: Deleted = Deleted::Hide;
}

impl ActionKind for Remove {
    const DELETED: Deleted = Deleted::ShowWithReason;
}

pub trait ThreadState {
    fn check(thread: &Thread) -> Result<(), WebError>;
}

pub struct AnyThread;
pub struct OpenThread;

impl ThreadState for AnyThread {
    fn check(_thread: &Thread) -> Result<(), WebError> {
        Ok(())
    }
}

impl ThreadState for OpenThread {
    fn check(thread: &Thread) -> Result<(), WebError> {
        if thread.archived {
            return Err(WebError::Forbidden);
        }

        Ok(())
    }
}

pub type RemoveAction = MessageAction<Remove>;
pub type OpenMessageAction = MessageAction<Add, OpenThread>;
pub type OpenRemoveAction = MessageAction<Remove, OpenThread>;

pub struct MessageAction<K = Add, C = AnyThread> {
    pub ctx: Ctx,
    pub pool: PgPool,
    pub session: Session,
    pub headers: HeaderMap,
    pub user_id: i64,
    pub thread: Thread,
    pub mid: i64,
    kind: PhantomData<(K, C)>,
}

impl<K, C> MessageAction<K, C> {
    pub async fn redirect(&self, flash: &str, return_to: Option<&str>) -> Result<Response, WebError> {
        let target = back_url(&self.ctx, &self.headers, &self.thread, self.mid, return_to);

        helpers::flash_or_json(&self.session, &self.headers, flash, &target).await
    }

    pub fn back_url_outside_thread(&self, return_to: Option<&str>) -> String {
        let fallback = paths::forum_url(&self.ctx, self.ctx.current_forum.as_deref());
        let target = return_target(&self.ctx.config, &self.ctx.visible_forums, &self.headers, return_to, &fallback);
        let target = if points_into_thread(target, &self.thread) {
            fallback.as_str()
        } else {
            target
        };

        with_anchor(target, Some(&format!("t{}", self.thread.thread_id)))
    }
}

fn back_url(ctx: &Ctx, headers: &HeaderMap, thread: &Thread, mid: i64, return_to: Option<&str>) -> String {
    let fallback = match ctx.current_forum.as_deref() {
        Some(forum) if ctx.is_blog => paths::blog_article_url(ctx, forum, thread),
        forum => paths::forum_url(ctx, forum),
    };
    let target = return_target(&ctx.config, &ctx.visible_forums, headers, return_to, &fallback);

    let anchor = if points_into_thread(target, thread) {
        format!("m{mid}")
    } else {
        format!("t{}", thread.thread_id)
    };

    with_anchor(target, Some(&anchor))
}

impl<K: ActionKind, C: ThreadState> FromRequestParts<AppState> for MessageAction<K, C> {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let CurrentUser(current_user) = CurrentUser::from_request_parts(parts, state).await?;
        let ctx = Ctx::from_request_parts(parts, state).await?;
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|(_, msg)| WebError::Internal(msg.to_owned()))?;
        let ThreadSlug(slug) = ThreadSlug::from_request_parts(parts, state).await?;
        let MessageId(mid) = MessageId::from_request_parts(parts, state).await?;

        let thread = base_query(&ctx)
            .slug(slug)
            .message_id(mid)
            .deleted(K::DELETED)
            .hide_invisible(false)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        C::check(&thread)?;

        Ok(Self {
            headers: parts.headers.clone(),
            pool: state.pool.clone(),
            user_id: current_user.user_id,
            ctx,
            session,
            thread,
            mid,
            kind: PhantomData,
        })
    }
}

fn points_into_thread(url: &str, thread: &Thread) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.ends_with(&thread.slug) || path.contains(&format!("{}/", thread.slug))
}
