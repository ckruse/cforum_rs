use super::{Actor, Policy};
use crate::cites::Cite;

#[cfg(test)]
mod tests;

pub struct VoteCite<'a> {
    actor: Actor<'a>,
    cite: &'a Cite,
}

impl<'a> VoteCite<'a> {
    pub fn new(actor: Actor<'a>, cite: &'a Cite) -> Self {
        Self { actor, cite }
    }
}

impl Policy for VoteCite<'_> {
    fn allowed(&self) -> bool {
        self.actor.user.is_some() && !self.cite.archived
    }
}
