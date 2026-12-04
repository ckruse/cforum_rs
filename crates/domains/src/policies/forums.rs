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

use super::{Actor, Policy};
use crate::abilities::session_access_forum;
use crate::forums::{Forum, ForumType};
use crate::groups::AccessLevel;

#[cfg(test)]
mod tests;

pub struct ReadForum<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
}

impl<'a> ReadForum<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum) -> Self {
        Self { actor, forum }
    }
}

impl Policy for ReadForum<'_> {
    fn allowed(&self) -> bool {
        session_access_forum(self.actor.user, self.forum, AccessLevel::Read)
    }
}

pub struct ModerateForum<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
}

impl<'a> ModerateForum<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum) -> Self {
        Self { actor, forum }
    }
}

impl Policy for ModerateForum<'_> {
    fn allowed(&self) -> bool {
        session_access_forum(self.actor.user, self.forum, AccessLevel::Moderate)
    }
}

pub struct CreateThread<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
}

impl<'a> CreateThread<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum) -> Self {
        Self { actor, forum }
    }
}

impl Policy for CreateThread<'_> {
    fn allowed(&self) -> bool {
        self.forum.active
            && self.forum.r#type != ForumType::Blog
            && session_access_forum(self.actor.user, self.forum, AccessLevel::Write)
    }
}

pub struct CreateArticle<'a> {
    actor: Actor<'a>,
    forum: &'a Forum,
}

impl<'a> CreateArticle<'a> {
    pub fn new(actor: Actor<'a>, forum: &'a Forum) -> Self {
        Self { actor, forum }
    }
}

impl Policy for CreateArticle<'_> {
    fn allowed(&self) -> bool {
        self.forum.active
            && self.forum.r#type == ForumType::Blog
            && self.forum.host.is_some()
            && session_access_forum(self.actor.user, self.forum, AccessLevel::Write)
    }
}
