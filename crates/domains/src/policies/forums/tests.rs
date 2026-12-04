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
use jiff_sqlx::ToSqlx;

use super::*;
use crate::accounts::SessionUser;
use crate::groups::{AccessLevel, Permission};

fn now() -> Timestamp {
    "2025-01-01T12:05:00Z".parse().unwrap()
}

fn forum(guest_access: AccessLevel, user_access: AccessLevel) -> Forum {
    let ts = now().to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    Forum {
        forum_id: 1,
        slug: "self".to_owned(),
        short_name: "self".to_owned(),
        name: "SELFHTML".to_owned(),
        description: None,
        keywords: None,
        guest_access,
        user_access,
        position: 0,
        active: true,
        visible: true,
        r#type: ForumType::Forum,
        created_at: ts,
        updated_at: ts,
        in_deletion: false,
        host: None,
    }
}

fn user(permissions: Vec<Permission>) -> SessionUser {
    let ts = now().to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    SessionUser {
        user_id: 1,
        username: "user1".to_owned(),
        email: None,
        admin: false,
        active: true,
        created_at: ts,
        updated_at: ts,
        avatar_file_name: None,
        avatar_content_type: None,
        avatar_file_size: None,
        avatar_updated_at: None,
        score: 10,
        activity: 0,
        last_visit: None,
        session_version: 1,
        unconfirmed: false,
        badges: Vec::new(),
        global_moderator: false,
        permissions,
        settings: None,
    }
}

fn admin() -> SessionUser {
    SessionUser {
        admin: true,
        ..user(Vec::new())
    }
}

fn permission(permission: AccessLevel) -> Permission {
    Permission {
        forum_group_permission_id: 1,
        group_id: 1,
        forum_id: 1,
        permission,
    }
}

fn signed_in(user: &SessionUser) -> Actor<'_> {
    Actor::new(Some(user), None)
}

#[test]
fn anonymous_users_create_threads_in_writable_forums() {
    let forum = forum(AccessLevel::Write, AccessLevel::Write);

    assert!(CreateThread::new(Actor::default(), &forum).allowed());
}

#[test]
fn creating_threads_needs_write_access() {
    let user = user(Vec::new());

    for (guest, user_access) in [
        (AccessLevel::Read, AccessLevel::Read),
        (AccessLevel::Answer, AccessLevel::Answer),
        (AccessLevel::None, AccessLevel::Read),
    ] {
        let forum = forum(guest, user_access);
        assert!(!CreateThread::new(Actor::default(), &forum).allowed(), "{guest:?}/{user_access:?}");
        assert!(!CreateThread::new(signed_in(&user), &forum).allowed(), "{guest:?}/{user_access:?}");
    }

    let forum = forum(AccessLevel::None, AccessLevel::Write);
    assert!(!CreateThread::new(Actor::default(), &forum).allowed());
    assert!(CreateThread::new(signed_in(&user), &forum).allowed());
}

#[test]
fn group_write_permission_allows_creating_threads() {
    let forum = forum(AccessLevel::Read, AccessLevel::Read);

    for granted in [AccessLevel::Write, AccessLevel::Moderate] {
        let user = user(vec![permission(granted)]);
        assert!(CreateThread::new(signed_in(&user), &forum).allowed(), "{granted:?}");
    }

    for granted in [AccessLevel::Read, AccessLevel::Answer] {
        let user = user(vec![permission(granted)]);
        assert!(!CreateThread::new(signed_in(&user), &forum).allowed(), "{granted:?}");
    }
}

#[test]
fn nobody_creates_threads_in_inactive_forums_or_blogs() {
    let admin = admin();

    let inactive = Forum {
        active: false,
        ..forum(AccessLevel::Write, AccessLevel::Write)
    };
    assert!(!CreateThread::new(signed_in(&admin), &inactive).allowed());

    let blog = Forum {
        r#type: ForumType::Blog,
        ..forum(AccessLevel::Write, AccessLevel::Write)
    };
    assert!(!CreateThread::new(signed_in(&admin), &blog).allowed());
}

#[test]
fn admins_create_threads_everywhere_else() {
    let admin = admin();
    let forum = forum(AccessLevel::None, AccessLevel::None);

    assert!(CreateThread::new(signed_in(&admin), &forum).allowed());
}

#[test]
fn articles_are_created_in_blogs_with_a_host() {
    let user = user(Vec::new());
    let blog = Forum {
        r#type: ForumType::Blog,
        host: Some("blog.example.org".to_owned()),
        ..forum(AccessLevel::None, AccessLevel::Write)
    };

    assert!(CreateArticle::new(signed_in(&user), &blog).allowed());
    assert!(!CreateArticle::new(Actor::default(), &blog).allowed());

    let without_host = Forum {
        host: None,
        ..blog.clone()
    };
    assert!(!CreateArticle::new(signed_in(&user), &without_host).allowed());

    assert!(!CreateArticle::new(signed_in(&admin()), &forum(AccessLevel::Write, AccessLevel::Write)).allowed());
}
