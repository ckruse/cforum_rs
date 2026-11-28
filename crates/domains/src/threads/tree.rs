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

use std::collections::HashMap;

use crate::messages::Message;
use crate::settings::{OpenClose, SortOrder};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub struct Node<'a> {
    pub message: &'a Message,
    pub children: Vec<Node<'a>>,
}

impl<'a> Node<'a> {
    pub fn find(&self, message_id: i64) -> Option<&Node<'a>> {
        if self.message.message_id == message_id {
            return Some(self);
        }

        self.children.iter().find_map(|child| child.find(message_id))
    }

    pub fn message_ids(&self) -> Vec<i64> {
        let mut ids = vec![self.message.message_id];

        for child in &self.children {
            ids.extend(child.message_ids());
        }

        ids
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(Node::count).sum::<usize>()
    }

    pub fn unread_count(&self) -> usize {
        usize::from(!self.message.is_read) + self.children.iter().map(Node::unread_count).sum::<usize>()
    }

    pub fn all_read(&self) -> bool {
        self.message.is_read && self.children.iter().all(Node::all_read)
    }
}

pub fn build(messages: &[Message], root_id: i64, order: SortOrder) -> Option<Node<'_>> {
    let root = messages.iter().find(|m| m.message_id == root_id)?;
    let mut by_parent: HashMap<i64, Vec<&Message>> = HashMap::new();

    for message in messages {
        if let Some(parent_id) = message.parent_id {
            by_parent.entry(parent_id).or_default().push(message);
        }
    }

    for siblings in by_parent.values_mut() {
        siblings.sort_by_key(|m| (m.created_at, m.message_id));

        if order == SortOrder::Descending {
            siblings.reverse();
        }
    }

    Some(subtree(root, &mut by_parent))
}

fn subtree<'a>(message: &'a Message, by_parent: &mut HashMap<i64, Vec<&'a Message>>) -> Node<'a> {
    let children = by_parent.remove(&message.message_id).unwrap_or_default();

    Node {
        message,
        children: children.into_iter().map(|child| subtree(child, by_parent)).collect(),
    }
}

pub fn is_open(stored: Option<OpenClose>, default: Option<OpenClose>, close_when_read: bool, all_read: bool) -> bool {
    match stored {
        Some(state) => state == OpenClose::Open,
        None if close_when_read && all_read => false,
        None => default != Some(OpenClose::Closed),
    }
}
