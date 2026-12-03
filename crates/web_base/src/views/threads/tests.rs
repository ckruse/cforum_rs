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

use cf_domains::messages::{Flags, MessageFormat};
use cf_domains::threads;
use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

fn thread(sticky: bool, no_archive: bool) -> Thread {
    let created_at = date(2026, 1, 1).at(12, 0, 0, 0).into();

    Thread {
        thread_id: 1,
        forum_id: 1,
        tid: None,
        message_id: 1,
        slug: "/2026/jan/01/foo".to_owned(),
        archived: false,
        deleted: false,
        sticky,
        flags: sqlx::types::Json(threads::Flags { no_archive }),
        created_at,
        updated_at: created_at,
        latest_message: created_at,
        open_state: None,
        is_invisible: false,
        messages: vec![],
    }
}

fn urls(actions: &[Action]) -> Vec<&str> {
    actions.iter().map(|a| a.url.as_str()).collect()
}

fn gets(actions: &[Action]) -> Vec<bool> {
    actions.iter().map(|a| a.get).collect()
}

fn message(user_id: Option<i64>, uuid: Option<&str>, upvotes: i32, downvotes: i32) -> Message {
    let created_at = date(2026, 1, 1).at(12, 0, 0, 0).into();

    Message {
        message_id: 1,
        thread_id: 1,
        forum_id: 1,
        parent_id: None,
        user_id,
        mid: None,
        upvotes,
        downvotes,
        draft: false,
        deleted: false,
        format: MessageFormat::Markdown,
        flags: sqlx::types::Json(Flags::default()),
        created_at,
        updated_at: created_at,
        author: "Author".to_owned(),
        uuid: uuid.map(str::to_owned),
        ip: None,
        email: None,
        homepage: None,
        problematic_site: None,
        subject: "Subject".to_owned(),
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

#[test]
fn suspicious_authors() {
    assert!(!is_suspicious("Jürgen Müller"));
    assert!(is_suspicious("Аdmin"));
    assert!(is_suspicious("tab\tname"));
}

#[test]
fn original_poster_by_user_id() {
    let root = message(Some(1), None, 0, 0);

    assert!(is_original_poster(&root, &message(Some(1), None, 0, 0)));
    assert!(!is_original_poster(&root, &message(Some(2), None, 0, 0)));
    assert!(!is_original_poster(&root, &message(None, None, 0, 0)));
}

#[test]
fn original_poster_by_uuid() {
    let root = message(None, Some("abc"), 0, 0);

    assert!(is_original_poster(&root, &message(None, Some("abc"), 0, 0)));
    assert!(!is_original_poster(&root, &message(None, Some("def"), 0, 0)));
    assert!(!is_original_poster(&message(None, Some(""), 0, 0), &message(None, Some(""), 0, 0)));
    assert!(!is_original_poster(&message(None, None, 0, 0), &message(None, None, 0, 0)));
}

#[test]
fn score_strs() {
    assert_eq!("–", score_str(&message(None, None, 0, 0)));
    assert_eq!("±0", score_str(&message(None, None, 2, 2)));
    assert_eq!("+3", score_str(&message(None, None, 4, 1)));
    assert_eq!("−2", score_str(&message(None, None, 1, 3)));
}

#[test]
fn score_titles() {
    assert_eq!("Bewertung: noch keine Stimmen", score_title(&message(None, None, 0, 0)));
    assert_eq!("Bewertung: +3", score_title(&message(None, None, 4, 1)));
}

#[test]
fn thread_actions_for_open_and_closed_threads() {
    let config = cf_fixtures::config();
    let thread = thread(false, false);

    let open = thread_actions(&config, &UrlFlags::default(), None, &thread, Some(true));
    assert_eq!(
        vec![
            "http://localhost:4001/all/2026/jan/01/foo/close",
            "http://localhost:4001/all/2026/jan/01/foo/hide",
            "http://localhost:4001/all/2026/jan/01/foo/mark-read",
        ],
        urls(&open)
    );

    let closed = thread_actions(&config, &UrlFlags::default(), None, &thread, Some(false));
    assert!(closed[0].url.ends_with("/open"));
    assert_eq!(vec![false, false, false], gets(&closed));
}

#[test]
fn thread_actions_without_toggle() {
    let config = cf_fixtures::config();
    let thread = thread(false, false);

    let actions = thread_actions(&config, &UrlFlags::default(), None, &thread, None);
    assert_eq!(
        vec![
            "http://localhost:4001/all/2026/jan/01/foo/hide",
            "http://localhost:4001/all/2026/jan/01/foo/mark-read",
        ],
        urls(&actions)
    );
}

#[test]
fn thread_actions_for_invisible_threads() {
    let config = cf_fixtures::config();
    let mut thread = thread(false, false);
    thread.is_invisible = true;

    let actions = thread_actions(&config, &UrlFlags::default(), None, &thread, None);
    assert_eq!(
        vec![
            "http://localhost:4001/all/2026/jan/01/foo/unhide",
            "http://localhost:4001/all/2026/jan/01/foo/mark-read",
        ],
        urls(&actions)
    );
}

#[test]
fn admin_thread_actions_toggle_state() {
    let config = cf_fixtures::config();

    let actions = admin_thread_actions(&config, &UrlFlags::default(), None, &thread(false, false));
    assert!(actions[0].url.ends_with("/sticky"));
    assert!(actions[1].url.ends_with("/move"));
    assert!(actions[2].url.ends_with("/no-archive"));
    assert_eq!(vec![false, true, false], gets(&actions));

    let actions = admin_thread_actions(&config, &UrlFlags::default(), None, &thread(true, true));
    assert!(actions[0].url.ends_with("/unsticky"));
    assert!(actions[2].url.ends_with("/do-archive"));
}

#[test]
fn message_actions_toggle_state_and_respect_subscribed_parent() {
    let config = cf_fixtures::config();
    let thread = thread(false, false);
    let mut msg = message(None, None, 0, 0);

    let actions = message_actions(&config, &UrlFlags::default(), None, &thread, &msg, false);
    assert_eq!(
        vec![
            "http://localhost:4001/all/2026/jan/01/foo/1/interesting",
            "http://localhost:4001/all/2026/jan/01/foo/1/subscribe",
        ],
        urls(&actions)
    );

    msg.is_interesting = true;
    msg.is_subscribed = true;
    let actions = message_actions(&config, &UrlFlags::default(), None, &thread, &msg, false);
    assert!(actions[0].url.ends_with("/boring"));
    assert!(actions[1].url.ends_with("/unsubscribe"));

    let actions = message_actions(&config, &UrlFlags::default(), None, &thread, &msg, true);
    assert_eq!(1, actions.len());
}

#[test]
fn admin_message_actions_depend_on_message() {
    let config = cf_fixtures::config();
    let thread = thread(false, false);
    let mut msg = message(None, None, 0, 0);

    let actions = admin_message_actions(&config, &UrlFlags::default(), None, &thread, &msg);
    assert_eq!(
        vec![
            "http://localhost:4001/all/2026/jan/01/foo/1/delete",
            "http://localhost:4001/all/2026/jan/01/foo/1/no-answer",
        ],
        urls(&actions)
    );
    assert_eq!(vec![true, true], gets(&actions));

    msg.deleted = true;
    msg.parent_id = Some(7);
    msg.flags.no_answer = true;
    let actions = admin_message_actions(&config, &UrlFlags::default(), None, &thread, &msg);
    assert_eq!(
        vec![
            "http://localhost:4001/all/2026/jan/01/foo/1/restore",
            "http://localhost:4001/all/2026/jan/01/foo/1/delete",
            "http://localhost:4001/all/2026/jan/01/foo/1/answer",
            "http://localhost:4001/all/2026/jan/01/foo/1/split",
        ],
        urls(&actions)
    );
    assert_eq!(vec![false, true, false, true], gets(&actions));
}

#[test]
fn admin_thread_actions_for_archived_threads_only_move() {
    let config = cf_fixtures::config();
    let mut thread = thread(true, true);
    thread.archived = true;

    let actions = admin_thread_actions(&config, &UrlFlags::default(), None, &thread);

    assert_eq!(vec!["http://localhost:4001/all/2026/jan/01/foo/move"], urls(&actions));
}

#[test]
fn message_actions_for_archived_threads_only_interesting() {
    let config = cf_fixtures::config();
    let mut thread = thread(false, false);
    thread.archived = true;
    let mut msg = message(None, None, 0, 0);
    msg.parent_id = Some(7);

    let actions = message_actions(&config, &UrlFlags::default(), None, &thread, &msg, false);
    assert_eq!(vec!["http://localhost:4001/all/2026/jan/01/foo/1/interesting"], urls(&actions));

    let actions = admin_message_actions(&config, &UrlFlags::default(), None, &thread, &msg);
    assert_eq!(vec!["http://localhost:4001/all/2026/jan/01/foo/1/delete"], urls(&actions));
}

#[test]
fn action_urls_carry_url_flags() {
    let config = cf_fixtures::config();
    let thread = thread(false, false);
    let flags = UrlFlags {
        view_all: false,
        show_read: true,
    };

    let actions = thread_actions(&config, &flags, None, &thread, Some(true));
    assert_eq!("http://localhost:4001/all/2026/jan/01/foo/close?srt=yes", actions[0].url);

    let actions = message_actions(&config, &flags, None, &thread, &message(None, None, 0, 0), false);
    assert_eq!("http://localhost:4001/all/2026/jan/01/foo/1/interesting?srt=yes", actions[0].url);
}
