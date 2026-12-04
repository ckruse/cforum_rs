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

use cf_domains::accounts;
use cf_domains::badges::BadgeType;
use cf_domains::groups::AccessLevel;
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, GroupBuilder, GroupUserBuilder, PermissionBuilder, UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn get_user_by_email_is_case_insensitive(db: PgPool) {
    let user = UserBuilder::new().email("leia@example.org").create(&db).await;

    let found = accounts::get_user_by_email("Leia@Example.org", &db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(user.user_id, found.user_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn get_user_by_email_ignores_inactive_users_and_users_in_deletion(db: PgPool) {
    UserBuilder::new()
        .email("luke@example.org")
        .active(false)
        .create(&db)
        .await;
    UserBuilder::new()
        .email("leia@example.org")
        .in_deletion(true)
        .create(&db)
        .await;

    for email in ["luke@example.org", "leia@example.org"] {
        assert!(accounts::get_user_by_email(email, &db).await.unwrap().is_none(), "{email}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn get_active_user_ignores_inactive_users_and_users_in_deletion(db: PgPool) {
    let active = UserBuilder::new().create(&db).await;
    let inactive = UserBuilder::new().active(false).create(&db).await;
    let in_deletion = UserBuilder::new().in_deletion(true).create(&db).await;

    assert!(accounts::get_active_user(active.user_id, &db).await.unwrap().is_some());
    assert!(
        accounts::get_active_user(inactive.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        accounts::get_active_user(in_deletion.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_moderators_skips_badge_holders_without_write_access_and_forums_in_deletion(db: PgPool) {
    ForumBuilder::new().user_access(AccessLevel::Answer).create(&db).await;
    let badge_holder = UserBuilder::new().create(&db).await;
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(&db)
        .await;
    BadgeUserBuilder::new()
        .user(&badge_holder)
        .badge(&badge)
        .active(true)
        .create(&db)
        .await;

    let deleted_forum = ForumBuilder::new().in_deletion(true).create(&db).await;
    let group_moderator = UserBuilder::new().create(&db).await;
    let group = GroupBuilder::new().create(&db).await;
    GroupUserBuilder::new()
        .group(&group)
        .user(&group_moderator)
        .create(&db)
        .await;
    PermissionBuilder::new()
        .group(&group)
        .forum(&deleted_forum)
        .permission(AccessLevel::Moderate)
        .create(&db)
        .await;

    let moderators = accounts::list_moderators(&db).await.unwrap();

    assert!(moderators.is_empty());
}
