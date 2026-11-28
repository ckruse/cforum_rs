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
