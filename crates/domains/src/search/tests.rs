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

use super::relevance;
use crate::messages::{Flags, Message, MessageFormat};

fn message() -> Message {
    let created_at = date(2025, 1, 1).at(12, 0, 0, 0).into();

    Message {
        message_id: 1,
        thread_id: 1,
        forum_id: 1,
        parent_id: None,
        user_id: None,
        mid: None,
        upvotes: 3,
        downvotes: 1,
        draft: false,
        deleted: false,
        format: MessageFormat::Markdown,
        flags: sqlx::types::Json(Flags {
            accepted: true,
            mentions: Vec::new(),
            no_answer_admin: None,
            no_answer: false,
            flagged: None,
            flagged_dup_url: None,
            reason: None,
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
fn relevance_matches_the_old_forum() {
    let expected = 1.0 + 0.2 + 0.5 + 0.02025;

    assert!((relevance(1.0, &message()) - expected).abs() < 1e-9);
}
