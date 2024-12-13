use super::{Actor, Policy};
use crate::abilities::{Access, session_access_forum};
use crate::forums::Forum;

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
        session_access_forum(self.actor.user, self.forum, Access::Read)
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
        session_access_forum(self.actor.user, self.forum, Access::Moderate)
    }
}
