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

use async_trait::async_trait;
use cf_core::CoreError;
use cf_domains::abilities::{self, Access};
use cf_domains::accounts::{SessionUser, SessionUserTrait};
use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::{Permission, PermissionType};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::{PgConnection, PgPool};

const NOTHING: [bool; 4] = [false, false, false, false];
const READ: [bool; 4] = [true, false, false, false];
const ANSWER: [bool; 4] = [true, true, false, false];
const WRITE: [bool; 4] = [true, true, true, false];
const EVERYTHING: [bool; 4] = [true, true, true, true];

fn timestamp() -> DateTime {
    jiff::civil::date(2023, 1, 1).at(0, 0, 0, 0).into()
}

fn forum(forum_id: i64, standard_permission: PermissionType) -> Forum {
    Forum {
        forum_id,
        slug: format!("forum-{forum_id}"),
        short_name: format!("Forum {forum_id}"),
        name: format!("Forum {forum_id}"),
        description: None,
        keywords: None,
        standard_permission,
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

fn grant(forum_id: i64, permission: PermissionType) -> Permission {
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

async fn accesses<T: SessionUserTrait>(user: Option<&T>, forum: &Forum, conn: &mut PgConnection) -> [bool; 4] {
    [
        abilities::access_forum(user, forum, Access::Read, conn).await.unwrap(),
        abilities::access_forum(user, forum, Access::Answer, conn)
            .await
            .unwrap(),
        abilities::access_forum(user, forum, Access::Write, conn).await.unwrap(),
        abilities::access_forum(user, forum, Access::Moderate, conn)
            .await
            .unwrap(),
    ]
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admin_has_full_access(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let admin = user(true, false, vec![]);
    let forum = forum(1, PermissionType::Private);

    assert_eq!(EVERYTHING, accesses(Some(&admin), &forum, &mut conn).await);
    assert!(abilities::visible_forum(Some(&admin), &forum, &[]));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn access_by_standard_permission(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let user = user(false, false, vec![]);

    let cases = [
        (PermissionType::Read, READ, READ),
        (PermissionType::Answer, ANSWER, ANSWER),
        (PermissionType::Write, WRITE, WRITE),
        (PermissionType::KnownRead, NOTHING, READ),
        (PermissionType::KnownWrite, NOTHING, WRITE),
        (PermissionType::Private, NOTHING, NOTHING),
    ];

    for (standard_permission, anonymous, logged_in) in cases {
        let forum = forum(1, standard_permission);

        let anonymous_access = accesses(None::<&SessionUser>, &forum, &mut conn).await;
        assert_eq!(anonymous, anonymous_access, "anonymous, {standard_permission:?}");
        assert_eq!(
            anonymous_access[0],
            abilities::visible_forum(None::<&SessionUser>, &forum, &[]),
            "anonymous visibility, {standard_permission:?}"
        );

        let user_access = accesses(Some(&user), &forum, &mut conn).await;
        assert_eq!(logged_in, user_access, "user, {standard_permission:?}");
        assert_eq!(
            user_access[0],
            abilities::visible_forum(Some(&user), &forum, &user.permissions),
            "user visibility, {standard_permission:?}"
        );
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn access_by_group_permission(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let forum = forum(1, PermissionType::Private);

    let cases = [
        (grant(1, PermissionType::Read), READ),
        (grant(1, PermissionType::Answer), ANSWER),
        (grant(1, PermissionType::Write), WRITE),
        (grant(1, PermissionType::Moderate), EVERYTHING),
        (grant(1, PermissionType::Private), READ),
        (grant(2, PermissionType::Moderate), NOTHING),
    ];

    for (permission, expected) in cases {
        let label = format!("{:?} on forum {}", permission.permission, permission.forum_id);
        let user = user(false, false, vec![permission]);

        let access = accesses(Some(&user), &forum, &mut conn).await;
        assert_eq!(expected, access, "{label}");
        assert_eq!(access[0], abilities::visible_forum(Some(&user), &forum, &user.permissions), "visibility, {label}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moderator_badge_grants_full_access_to_readable_forums(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();

    let cases = [
        (PermissionType::Read, vec![], EVERYTHING),
        (PermissionType::KnownRead, vec![], EVERYTHING),
        (PermissionType::Private, vec![], NOTHING),
        (PermissionType::Private, vec![grant(1, PermissionType::Read)], EVERYTHING),
    ];

    for (standard_permission, permissions, expected) in cases {
        let label = format!("{standard_permission:?} with {} grant(s)", permissions.len());
        let moderator = user(false, true, permissions);
        let forum = forum(1, standard_permission);

        assert_eq!(expected, accesses(Some(&moderator), &forum, &mut conn).await, "{label}");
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
    let forum = forum(1, PermissionType::Read);

    for permissions_fail in [true, false] {
        let user = FailingUser { permissions_fail };

        assert!(
            abilities::access_forum(Some(&user), &forum, Access::Read, &mut conn)
                .await
                .is_err()
        );
    }
}

fn session_accesses(user: Option<&SessionUser>, forum: &Forum) -> [bool; 4] {
    [
        abilities::session_access_forum(user, forum, Access::Read),
        abilities::session_access_forum(user, forum, Access::Answer),
        abilities::session_access_forum(user, forum, Access::Write),
        abilities::session_access_forum(user, forum, Access::Moderate),
    ]
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn session_access_matches_access_forum(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();

    let standard_permissions = [
        PermissionType::Read,
        PermissionType::Answer,
        PermissionType::Write,
        PermissionType::KnownRead,
        PermissionType::KnownWrite,
        PermissionType::Private,
    ];

    let users = [
        user(true, false, vec![]),
        user(false, false, vec![]),
        user(false, true, vec![]),
        user(false, false, vec![grant(1, PermissionType::Read)]),
        user(false, false, vec![grant(1, PermissionType::Answer)]),
        user(false, false, vec![grant(1, PermissionType::Write)]),
        user(false, false, vec![grant(1, PermissionType::Moderate)]),
        user(false, false, vec![grant(2, PermissionType::Moderate)]),
        user(false, true, vec![grant(1, PermissionType::Read)]),
    ];

    for standard_permission in standard_permissions {
        let forum = forum(1, standard_permission);

        assert_eq!(
            accesses(None::<&SessionUser>, &forum, &mut conn).await,
            session_accesses(None, &forum),
            "anonymous, {standard_permission:?}"
        );

        for (i, user) in users.iter().enumerate() {
            assert_eq!(
                accesses(Some(user), &forum, &mut conn).await,
                session_accesses(Some(user), &forum),
                "user {i}, {standard_permission:?}"
            );
        }
    }
}
