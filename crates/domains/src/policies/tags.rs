use super::{Actor, Policy};
use crate::badges::BadgeType;

#[cfg(test)]
mod tests;

pub struct CreateTag<'a> {
    actor: Actor<'a>,
}

impl<'a> CreateTag<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for CreateTag<'_> {
    fn allowed(&self) -> bool {
        self.actor.admin()
            || self.actor.has_badge(BadgeType::CreateTag)
            || self.actor.has_badge(BadgeType::ModeratorTools)
    }
}

pub struct EditTag<'a> {
    actor: Actor<'a>,
}

impl<'a> EditTag<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for EditTag<'_> {
    fn allowed(&self) -> bool {
        self.actor.admin() || self.actor.has_badge(BadgeType::ModeratorTools)
    }
}

pub struct EditTagSynonyms<'a> {
    actor: Actor<'a>,
}

impl<'a> EditTagSynonyms<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for EditTagSynonyms<'_> {
    fn allowed(&self) -> bool {
        EditTag::new(self.actor).allowed() || self.actor.has_badge(BadgeType::CreateTagSynonym)
    }
}
