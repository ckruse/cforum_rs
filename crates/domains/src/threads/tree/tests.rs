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

use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;
use crate::messages::{Flags, MessageFormat};

fn message(message_id: i64, parent_id: Option<i64>, minute: i8) -> Message {
    let created_at = date(2024, 1, 1).at(12, minute, 0, 0).into();

    Message {
        message_id,
        thread_id: 1,
        forum_id: 1,
        parent_id,
        user_id: None,
        mid: None,
        upvotes: 0,
        downvotes: 0,
        draft: false,
        deleted: false,
        format: MessageFormat::Markdown,
        flags: sqlx::types::Json(Flags::default()),
        created_at,
        updated_at: created_at,
        author: format!("Author {message_id}"),
        uuid: None,
        ip: None,
        email: None,
        homepage: None,
        problematic_site: None,
        subject: format!("Subject {message_id}"),
        content: String::new(),
        editor_id: None,
        edit_author: None,
        thumbnail: None,
        thumbnail_alt: None,
        excerpt: None,
        is_read: false,
        is_subscribed: false,
        is_interesting: false,
        own_vote: None,
        user: None,
        tags: vec![],
    }
}

fn ids(nodes: &[Node<'_>]) -> Vec<i64> {
    nodes.iter().map(|n| n.message.message_id).collect()
}

#[test]
fn build_sorts_siblings_ascending() {
    let messages = vec![
        message(1, None, 0),
        message(4, Some(1), 3),
        message(2, Some(1), 1),
        message(3, Some(2), 2),
        message(5, Some(1), 1),
    ];

    let root = build(&messages, 1, SortOrder::Ascending).unwrap();

    assert_eq!(1, root.message.message_id);
    assert_eq!(vec![2, 5, 4], ids(&root.children));
    assert_eq!(vec![3], ids(&root.children[0].children));
    assert_eq!(5, root.count());
}

#[test]
fn build_sorts_siblings_descending() {
    let messages = vec![message(1, None, 0), message(2, Some(1), 1), message(3, Some(1), 2)];

    let root = build(&messages, 1, SortOrder::Descending).unwrap();

    assert_eq!(vec![3, 2], ids(&root.children));
}

#[test]
fn build_drops_orphans() {
    let messages = vec![message(1, None, 0), message(2, Some(1), 1), message(4, Some(3), 2)];

    let root = build(&messages, 1, SortOrder::Ascending).unwrap();

    assert_eq!(vec![2], ids(&root.children));
    assert_eq!(2, root.count());
}

#[test]
fn build_without_root_returns_none() {
    let messages = vec![message(2, Some(1), 1)];

    assert!(build(&messages, 1, SortOrder::Ascending).is_none());
}

#[test]
fn all_read_checks_whole_tree() {
    let mut messages = vec![message(1, None, 0), message(2, Some(1), 1)];
    messages[0].is_read = true;

    assert!(!build(&messages, 1, SortOrder::Ascending).unwrap().all_read());

    messages[1].is_read = true;

    assert!(build(&messages, 1, SortOrder::Ascending).unwrap().all_read());
}

#[test]
fn is_open_prefers_stored_state() {
    assert!(is_open(Some(OpenClose::Open), Some(OpenClose::Closed), true, true));
    assert!(!is_open(Some(OpenClose::Closed), Some(OpenClose::Open), false, false));
}

#[test]
fn is_open_closes_read_threads() {
    assert!(!is_open(None, Some(OpenClose::Open), true, true));
    assert!(is_open(None, Some(OpenClose::Open), true, false));
    assert!(is_open(None, None, false, true));
}

#[test]
fn is_open_uses_default() {
    assert!(is_open(None, None, false, false));
    assert!(is_open(None, Some(OpenClose::Open), false, false));
    assert!(!is_open(None, Some(OpenClose::Closed), false, false));
}

#[test]
fn find_returns_nested_node() {
    let messages = vec![message(1, None, 0), message(2, Some(1), 1), message(3, Some(2), 2)];
    let root = build(&messages, 1, SortOrder::Ascending).unwrap();

    assert_eq!(Some(3), root.find(3).map(|n| n.message.message_id));
    assert_eq!(Some(1), root.find(1).map(|n| n.message.message_id));
}

#[test]
fn message_ids_lists_reachable_messages_depth_first() {
    let messages = vec![
        message(1, None, 0),
        message(2, Some(1), 1),
        message(3, Some(2), 2),
        message(4, Some(1), 3),
        message(5, Some(99), 4),
    ];
    let root = build(&messages, 1, SortOrder::Ascending).unwrap();

    assert_eq!(vec![1, 2, 3, 4], root.message_ids());
}
