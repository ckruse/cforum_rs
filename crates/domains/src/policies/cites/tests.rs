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

use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::{DateTime, ToSqlx};

use super::*;
use crate::accounts::SessionUser;

fn ts() -> DateTime {
    "2025-01-01T12:05:00Z"
        .parse::<Timestamp>()
        .unwrap()
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .to_sqlx()
}

fn user() -> SessionUser {
    SessionUser {
        user_id: 1,
        username: "user1".to_owned(),
        email: None,
        admin: false,
        active: true,
        created_at: ts(),
        updated_at: ts(),
        avatar_file_name: None,
        avatar_content_type: None,
        avatar_file_size: None,
        avatar_updated_at: None,
        score: 0,
        activity: 0,
        last_visit: None,
        session_version: 1,
        unconfirmed: false,
        badges: Vec::new(),
        global_moderator: false,
        permissions: Vec::new(),
        settings: None,
    }
}

fn cite(archived: bool) -> Cite {
    Cite {
        cite_id: 1,
        old_id: None,
        user_id: None,
        message_id: None,
        url: "https://example.org/".to_owned(),
        author: "author".to_owned(),
        creator: None,
        creator_user_id: None,
        cite: "cite".to_owned(),
        created_at: ts(),
        updated_at: ts(),
        cite_date: ts(),
        archived,
        user: None,
        creator_user: None,
        message: None,
        votes: Vec::new(),
    }
}

#[test]
fn signed_in_users_may_vote_on_open_cites_only() {
    let user = user();
    let signed_in = Actor::new(Some(&user), None);

    assert!(VoteCite::new(signed_in, &cite(false)).allowed());
    assert!(!VoteCite::new(signed_in, &cite(true)).allowed());
    assert!(!VoteCite::new(Actor::default(), &cite(false)).allowed());
}

#[test]
fn only_signed_in_users_may_create_cites() {
    let user = user();

    assert!(CreateCite::new(Actor::new(Some(&user), None)).allowed());
    assert!(!CreateCite::new(Actor::default()).allowed());
}

#[test]
fn only_admins_may_edit_and_delete_cites() {
    let user = user();
    let admin = SessionUser {
        admin: true,
        ..user.clone()
    };

    assert!(EditCite::new(Actor::new(Some(&admin), None)).allowed());
    assert!(!EditCite::new(Actor::new(Some(&user), None)).allowed());
    assert!(!EditCite::new(Actor::default()).allowed());

    assert!(DeleteCite::new(Actor::new(Some(&admin), None)).allowed());
    assert!(!DeleteCite::new(Actor::new(Some(&user), None)).allowed());
    assert!(!DeleteCite::new(Actor::default()).allowed());
}
