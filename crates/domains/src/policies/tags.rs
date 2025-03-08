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
