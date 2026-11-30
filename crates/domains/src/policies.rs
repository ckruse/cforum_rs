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

use cf_core::CoreError;

use crate::accounts::SessionUser;
use crate::badges::BadgeType;
use crate::messages::Message;

pub mod cites;
pub mod events;
pub mod forums;
pub mod messages;
pub mod tags;

pub use cites::{CreateCite, DeleteCite, EditCite, VoteCite};
pub use events::{AttendEvent, ChangeAttendee, SeeEvent};
pub use forums::{CreateArticle, CreateThread, ModerateForum, ReadForum};
pub use messages::{
    AcceptMessage, AnswerMessage, EditArticle, EditMessage, ModerateMessage, RetagMessage, VoteMessage,
};
pub use tags::{CreateTag, EditTag, EditTagSynonyms};

pub use crate::messages::votes::VoteType;

pub trait Policy {
    fn allowed(&self) -> bool;

    fn check(&self) -> Result<(), CoreError> {
        if self.allowed() {
            Ok(())
        } else {
            Err(CoreError::Forbidden)
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Actor<'a> {
    pub user: Option<&'a SessionUser>,
    pub uuid: Option<&'a str>,
}

impl<'a> Actor<'a> {
    pub fn new(user: Option<&'a SessionUser>, uuid: Option<&'a str>) -> Self {
        Self { user, uuid }
    }

    pub fn admin(&self) -> bool {
        self.user.is_some_and(|u| u.admin)
    }

    pub fn has_badge(&self, badge: BadgeType) -> bool {
        self.user.is_some_and(|u| u.has_badge(badge))
    }

    pub fn owns(&self, message: &Message) -> bool {
        if let Some(user) = self.user
            && message.user_id == Some(user.user_id)
        {
            return true;
        }

        match (self.uuid, message.uuid.as_deref()) {
            (Some(own), Some(uuid)) => !uuid.is_empty() && own == uuid,
            _ => false,
        }
    }
}
