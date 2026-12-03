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

use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::DateTime;

use super::{Actor, ModerateForum, Policy, ReadForum};
use crate::abilities::{Access, session_access_forum};
use crate::badges::BadgeType;
use crate::forums::{Forum, ForumType};
use crate::messages::Message;
use crate::messages::votes::VoteType;
use crate::settings::Options;
use crate::threads::Thread;

#[cfg(test)]
mod tests;

const DEFAULT_MAX_EDITABLE_AGE: i64 = 10;

pub struct AnswerMessage<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
    thread: &'a Thread,
    parent: &'a Message,
}

impl<'a> AnswerMessage<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum, thread: &'a Thread, parent: &'a Message) -> Self {
        Self {
            actor,
            forum,
            thread,
            parent,
        }
    }
}

impl Policy for AnswerMessage<'_> {
    fn allowed(&self) -> bool {
        self.forum.active
            && !self.thread.archived
            && self.parent.is_open()
            && session_access_forum(self.actor.user, self.forum, Access::Answer)
    }
}

pub struct EditMessage<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
    thread: &'a Thread,
    message: &'a Message,
    settings: &'a Options,
    now: Timestamp,
}

impl<'a> EditMessage<'a> {
    pub fn new(
        actor: Actor<'a>,
        forum: &'a Forum,
        thread: &'a Thread,
        message: &'a Message,
        settings: &'a Options,
    ) -> Self {
        Self {
            actor,
            forum,
            thread,
            message,
            settings,
            now: Timestamp::now(),
        }
    }

    pub fn now(mut self, now: Timestamp) -> Self {
        self.now = now;
        self
    }

    fn edit_badge(&self) -> bool {
        if self.message.parent_id.is_none() {
            self.actor.has_badge(BadgeType::EditQuestion) || self.actor.has_badge(BadgeType::EditAnswer)
        } else {
            self.actor.has_badge(BadgeType::EditAnswer)
        }
    }

    fn has_answers(&self) -> bool {
        self.thread
            .messages
            .iter()
            .any(|m| m.parent_id == Some(self.message.message_id))
    }
}

impl Policy for EditMessage<'_> {
    fn allowed(&self) -> bool {
        let message = self.message;
        let settings = self.settings;

        if self.forum.r#type == ForumType::Blog && message.parent_id.is_none() {
            return false;
        }

        if self.thread.archived || !self.forum.active {
            return self.actor.admin();
        }

        if ModerateForum::new(self.actor, self.forum).allowed() {
            return true;
        }

        let max_age = settings.max_editable_age.unwrap_or(DEFAULT_MAX_EDITABLE_AGE);

        settings.editing_enabled != Some(false)
            && message.is_open()
            && !(settings.edit_until_has_answer != Some(false) && self.has_answers())
            && age_minutes(&message.created_at, self.now) < max_age
            && (self.actor.owns(message) || self.edit_badge())
    }
}

pub struct EditArticle<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
    thread: &'a Thread,
    message: &'a Message,
}

impl<'a> EditArticle<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum, thread: &'a Thread, message: &'a Message) -> Self {
        Self {
            actor,
            forum,
            thread,
            message,
        }
    }

    fn author(&self) -> bool {
        let user = self.actor.user;

        user.is_some_and(|user| self.message.user_id == Some(user.user_id))
            && session_access_forum(user, self.forum, Access::Write)
            && !self.message.deleted
    }
}

impl Policy for EditArticle<'_> {
    fn allowed(&self) -> bool {
        if self.forum.r#type != ForumType::Blog || self.message.parent_id.is_some() {
            return false;
        }

        if self.thread.archived || !self.forum.active {
            return self.actor.admin() || self.author();
        }

        ModerateForum::new(self.actor, self.forum).allowed() || self.author()
    }
}

pub struct RetagMessage<'a> {
    edit: EditMessage<'a>,
}

impl<'a> RetagMessage<'a> {
    pub fn new(
        actor: Actor<'a>,
        forum: &'a Forum,
        thread: &'a Thread,
        message: &'a Message,
        settings: &'a Options,
    ) -> Self {
        Self {
            edit: EditMessage::new(actor, forum, thread, message, settings),
        }
    }

    pub fn now(mut self, now: Timestamp) -> Self {
        self.edit = self.edit.now(now);
        self
    }
}

impl Policy for RetagMessage<'_> {
    fn allowed(&self) -> bool {
        let edit = &self.edit;

        if edit.thread.archived || !edit.forum.active {
            return edit.actor.admin();
        }

        ModerateForum::new(edit.actor, edit.forum).allowed()
            || edit.allowed()
            || (edit.actor.has_badge(BadgeType::Retag) && edit.message.is_open())
    }
}

pub struct ModerateMessage<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
    with_reason: bool,
}

impl<'a> ModerateMessage<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum, with_reason: bool) -> Self {
        Self {
            actor,
            forum,
            with_reason,
        }
    }
}

impl Policy for ModerateMessage<'_> {
    fn allowed(&self) -> bool {
        if self.with_reason {
            ModerateForum::new(self.actor, self.forum).allowed()
        } else {
            self.actor.admin()
        }
    }
}

pub struct VoteMessage<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
    thread: &'a Thread,
    message: &'a Message,
    vote_type: VoteType,
}

impl<'a> VoteMessage<'a> {
    pub fn new(
        actor: Actor<'a>,
        forum: &'a Forum,
        thread: &'a Thread,
        message: &'a Message,
        vote_type: VoteType,
    ) -> Self {
        Self {
            actor,
            forum,
            thread,
            message,
            vote_type,
        }
    }
}

impl Policy for VoteMessage<'_> {
    fn allowed(&self) -> bool {
        let Some(user) = self.actor.user else {
            return false;
        };

        let badge = match self.vote_type {
            VoteType::Up => BadgeType::Upvote,
            VoteType::Down => BadgeType::Downvote,
        };

        !self.thread.archived
            && self.forum.active
            && ReadForum::new(self.actor, self.forum).allowed()
            && (user.admin || user.has_badge(badge))
            && self.message.is_open()
            && !self.actor.owns(self.message)
            && (self.vote_type == VoteType::Up || user.score > 0 || self.message.own_vote == Some(VoteType::Down))
    }
}

pub struct AcceptMessage<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
    thread: &'a Thread,
    message: &'a Message,
}

impl<'a> AcceptMessage<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum, thread: &'a Thread, message: &'a Message) -> Self {
        Self {
            actor,
            forum,
            thread,
            message,
        }
    }
}

impl Policy for AcceptMessage<'_> {
    fn allowed(&self) -> bool {
        let Some(root) = self.thread.root() else {
            return false;
        };

        !self.thread.archived
            && self.forum.active
            && (self.message.flags.accepted || self.message.parent_id.is_some())
            && session_access_forum(self.actor.user, self.forum, Access::Write)
            && root.is_open()
            && (self.actor.admin() || ModerateForum::new(self.actor, self.forum).allowed() || self.actor.owns(root))
    }
}

fn age_minutes(value: &DateTime, now: Timestamp) -> i64 {
    let created = value
        .to_jiff()
        .to_zoned_datetime(TimeZone::UTC)
        .expect("UTC conversion never fails")
        .timestamp();

    (now.as_second() - created.as_second()) / 60
}
