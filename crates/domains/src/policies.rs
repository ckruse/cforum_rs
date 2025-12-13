use cf_core::CoreError;

use crate::accounts::SessionUser;
use crate::badges::BadgeType;
use crate::messages::Message;

pub mod cites;
pub mod forums;
pub mod media;
pub mod messages;
pub mod tags;

pub use cites::{CreateCite, DeleteCite, EditCite, VoteCite};
pub use forums::{CreateThread, ModerateForum, ReadForum};
pub use media::{DeleteImage, ListImages};
pub use messages::{AcceptMessage, AnswerMessage, EditMessage, ModerateMessage, RetagMessage, VoteMessage};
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
