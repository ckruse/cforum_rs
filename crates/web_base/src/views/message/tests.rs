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
use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

fn message(deleted: bool, reason: Option<&str>) -> Message {
    let created_at = date(2026, 1, 1).at(12, 0, 0, 0).into();

    Message {
        message_id: 1,
        thread_id: 1,
        forum_id: 1,
        parent_id: None,
        user_id: None,
        mid: None,
        upvotes: 0,
        downvotes: 0,
        draft: false,
        deleted,
        format: MessageFormat::Markdown,
        flags: sqlx::types::Json(Flags {
            reason: reason.map(str::to_owned),
            mentions: Vec::new(),
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            custom_reason: None,
        }),
        created_at,
        updated_at: created_at,
        author: "Author".to_owned(),
        uuid: None,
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
fn web_url_accepts_only_http_urls() {
    assert_eq!(Some("https://example.org/"), web_url(" https://example.org/ "));
    assert_eq!(Some("HTTP://example.org/"), web_url("HTTP://example.org/"));
    assert_eq!(None, web_url("javascript:alert(1)"));
    assert_eq!(None, web_url("example.org"));
    assert_eq!(None, web_url(""));
}

#[test]
fn moderation_text_without_reason_is_none() {
    assert_eq!(None, moderation_text(&message(true, None)));
    assert_eq!(None, moderation_text(&message(true, Some(""))));
}

#[test]
fn moderation_text_localizes_known_reasons() {
    assert_eq!(
        Some("Dieser Beitrag wurde gelöscht: Beitrag ist Spam.".to_owned()),
        moderation_text(&message(true, Some("spam")))
    );
    assert_eq!(
        Some("Dieser Beitrag wurde gesperrt: Beitrag ist rechtlich problematisch.".to_owned()),
        moderation_text(&message(false, Some("illegal")))
    );
}

#[test]
fn moderation_text_keeps_custom_reasons() {
    assert_eq!(
        Some("Dieser Beitrag wurde gelöscht: Doppelpost".to_owned()),
        moderation_text(&message(true, Some("Doppelpost")))
    );
}

#[test]
fn vote_button_title_follows_pressed_state() {
    let mut button = VoteButton {
        label: "Als Lösung akzeptieren",
        pressed_title: "Als Lösung akzeptiert – erneut klicken zum Zurücknehmen",
        url: String::new(),
        class: "accept",
        pressed: false,
    };

    assert_eq!("Als Lösung akzeptieren", button.title());

    button.pressed = true;
    assert_eq!("Als Lösung akzeptiert – erneut klicken zum Zurücknehmen", button.title());
}
