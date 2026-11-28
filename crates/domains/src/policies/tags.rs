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
