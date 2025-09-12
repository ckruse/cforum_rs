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

pub struct CreateCite<'a> {
    actor: Actor<'a>,
}

impl<'a> CreateCite<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for CreateCite<'_> {
    fn allowed(&self) -> bool {
        self.actor.user.is_some()
    }
}

pub struct EditCite<'a> {
    actor: Actor<'a>,
}

impl<'a> EditCite<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for EditCite<'_> {
    fn allowed(&self) -> bool {
        self.actor.admin()
    }
}

pub struct DeleteCite<'a> {
    actor: Actor<'a>,
}

impl<'a> DeleteCite<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for DeleteCite<'_> {
    fn allowed(&self) -> bool {
        self.actor.admin()
    }
}
