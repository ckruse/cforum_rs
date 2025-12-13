use super::{Actor, Policy};

pub struct ListImages<'a> {
    actor: Actor<'a>,
}

impl<'a> ListImages<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for ListImages<'_> {
    fn allowed(&self) -> bool {
        self.actor.admin()
    }
}

pub struct DeleteImage<'a> {
    actor: Actor<'a>,
}

impl<'a> DeleteImage<'a> {
    pub fn new(actor: Actor<'a>) -> Self {
        Self { actor }
    }
}

impl Policy for DeleteImage<'_> {
    fn allowed(&self) -> bool {
        self.actor.admin()
    }
}
