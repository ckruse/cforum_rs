use super::{Actor, Policy};
use crate::abilities::{Access, session_access_forum};
use crate::forums::{Forum, ForumType};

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
            && session_access_forum(self.actor.user, self.forum, Access::Write)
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
            && session_access_forum(self.actor.user, self.forum, Access::Write)
    }
}
