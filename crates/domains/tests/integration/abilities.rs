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

use AccessLevel::{Answer, Moderate, None as Nothing, Read, Write};
use async_trait::async_trait;
use cf_core::CoreError;
use cf_domains::abilities;
use cf_domains::accounts::{SessionUser, SessionUserTrait};
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::{AccessLevel, Permission};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::{PgConnection, PgPool};

fn timestamp() -> DateTime {
    jiff::civil::date(2023, 1, 1).at(0, 0, 0, 0).into()
}

fn forum(forum_id: i64, guest_access: AccessLevel, user_access: AccessLevel) -> Forum {
    Forum {
        forum_id,
        slug: format!("forum-{forum_id}"),
        short_name: format!("Forum {forum_id}"),
        name: format!("Forum {forum_id}"),
        description: None,
        keywords: None,
        guest_access,
        user_access,
        position: 0,
        active: true,
        visible: true,
        r#type: ForumType::Forum,
        created_at: timestamp(),
        updated_at: timestamp(),
        in_deletion: false,
        host: None,
    }
}

fn grant(forum_id: i64, permission: AccessLevel) -> Permission {
    Permission {
        forum_group_permission_id: 1,
        group_id: 1,
        forum_id,
        permission,
    }
}

fn user(admin: bool, moderator: bool, permissions: Vec<Permission>) -> SessionUser {
    SessionUser {
        user_id: 1,
        username: "luke".to_owned(),
        email: None,
        admin,
        active: true,
        created_at: timestamp(),
        updated_at: timestamp(),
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
        global_moderator: moderator,
        permissions,
        settings: None,
    }
}

async fn level<T: SessionUserTrait>(user: Option<&T>, forum: &Forum, conn: &mut PgConnection) -> AccessLevel {
    abilities::access_level(user, forum, conn).await.unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_has_full_access(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let admin = user(true, false, vec![]);
    let forum = forum(1, Nothing, Nothing);

    assert_eq!(Moderate, level(Some(&admin), &forum, &mut conn).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn guests_and_users_get_their_forum_level(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let user = user(false, false, vec![]);

    let cases = [
        (Nothing, Nothing),
        (Read, Read),
        (Nothing, Answer),
        (Read, Write),
        (Write, Write),
    ];

    for (guest_access, user_access) in cases {
        let forum = forum(1, guest_access, user_access);

        assert_eq!(guest_access, level(None::<&SessionUser>, &forum, &mut conn).await, "{forum:?}");
        assert_eq!(user_access, level(Some(&user), &forum, &mut conn).await, "{forum:?}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn groups_raise_the_level_to_their_highest_grant(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let forum = forum(1, Nothing, Answer);

    let cases = [
        (vec![grant(1, Read)], Answer),
        (vec![grant(1, Write)], Write),
        (vec![grant(1, Read), grant(1, Moderate)], Moderate),
        (vec![grant(2, Moderate)], Answer),
    ];

    for (permissions, expected) in cases {
        let label = format!("{permissions:?}");
        let user = user(false, false, permissions);

        assert_eq!(expected, level(Some(&user), &forum, &mut conn).await, "{label}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderator_badge_moderates_forums_with_write_level(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();

    let cases = [
        (forum(1, Nothing, Write), vec![], Moderate),
        (forum(1, Nothing, Nothing), vec![grant(1, Write)], Moderate),
        (forum(1, Read, Answer), vec![], Answer),
        (forum(1, Nothing, Nothing), vec![grant(1, Read)], Read),
        (forum(1, Nothing, Nothing), vec![], Nothing),
    ];

    for (forum, permissions, expected) in cases {
        let label = format!("{forum:?} {permissions:?}");
        let moderator = user(false, true, permissions);

        assert_eq!(expected, level(Some(&moderator), &forum, &mut conn).await, "{label}");
    }
}

struct FailingUser {
    permissions_fail: bool,
}

#[async_trait]
impl SessionUserTrait for FailingUser {
    fn is_admin(&self) -> bool {
        false
    }

    async fn is_global_moderator(&self, _db: &mut PgConnection) -> Result<bool, CoreError> {
        Err(CoreError::General("moderator state unavailable".to_owned()))
    }

    async fn permissions(&self, _db: &mut PgConnection) -> Result<Vec<Permission>, CoreError> {
        if self.permissions_fail {
            Err(CoreError::General("permissions unavailable".to_owned()))
        } else {
            Ok(vec![])
        }
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn fails_when_user_data_cannot_be_loaded(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let forum = forum(1, Read, Read);

    for permissions_fail in [true, false] {
        let user = FailingUser { permissions_fail };

        assert!(
            abilities::access_forum(Some(&user), &forum, Read, &mut conn)
                .await
                .is_err()
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn session_level_matches_access_level(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();

    let forums = [
        forum(1, Nothing, Nothing),
        forum(1, Read, Read),
        forum(1, Nothing, Write),
        forum(1, Answer, Write),
    ];

    let users = [
        user(true, false, vec![]),
        user(false, false, vec![]),
        user(false, true, vec![]),
        user(false, false, vec![grant(1, Answer)]),
        user(false, false, vec![grant(1, Moderate)]),
        user(false, true, vec![grant(1, Write)]),
    ];

    for forum in &forums {
        assert_eq!(
            level(None::<&SessionUser>, forum, &mut conn).await,
            abilities::session_access_level(None, forum),
            "anonymous, {forum:?}"
        );

        for (i, user) in users.iter().enumerate() {
            assert_eq!(
                level(Some(user), forum, &mut conn).await,
                abilities::session_access_level(Some(user), forum),
                "user {i}, {forum:?}"
            );
        }
    }
}
