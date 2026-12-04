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

use std::sync::Arc;

use cf_core::time;
use cf_domains::accounts::{self, SessionUserTrait, User};
use cf_domains::badges::BadgeType;
use cf_domains::groups::{AccessLevel, Permission};
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, GroupBuilder, GroupUserBuilder, PermissionBuilder, UserBuilder,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn give_moderator_badge(user: &User, active: bool, db: &PgPool) {
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(db)
        .await;
    BadgeUserBuilder::new()
        .user(user)
        .badge(&badge)
        .active(active)
        .create(db)
        .await;
}

fn permission_ids(permissions: &[Permission]) -> Vec<i64> {
    let mut ids: Vec<i64> = permissions.iter().map(|p| p.forum_group_permission_id).collect();
    ids.sort_unstable();
    ids
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn session_user_is_moderator_with_active_badge(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    give_moderator_badge(&user, true, &db).await;

    let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();
    let mut conn = db.acquire().await.unwrap();

    assert!(su.global_moderator);
    assert!(su.is_global_moderator(&mut conn).await.unwrap());
    assert!(user.is_global_moderator(&mut conn).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn inactive_badge_does_not_make_moderator(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    give_moderator_badge(&user, false, &db).await;

    let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();
    let mut conn = db.acquire().await.unwrap();

    assert!(!su.global_moderator);
    assert!(!su.is_global_moderator(&mut conn).await.unwrap());
    assert!(!user.is_global_moderator(&mut conn).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn session_user_has_active_badges_only(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let upvote = BadgeBuilder::new().badge_type(BadgeType::Upvote).create(&db).await;
    let retag = BadgeBuilder::new().badge_type(BadgeType::Retag).create(&db).await;
    BadgeUserBuilder::new().user(&user).badge(&upvote).create(&db).await;
    BadgeUserBuilder::new()
        .user(&user)
        .badge(&retag)
        .active(false)
        .create(&db)
        .await;

    let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();

    assert_eq!(vec![BadgeType::Upvote], su.badges);
    assert!(su.has_badge(BadgeType::Upvote));
    assert!(!su.has_badge(BadgeType::Retag));
    assert!(!su.global_moderator);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn session_user_has_permissions_of_own_groups(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let other_forum = ForumBuilder::new().create(&db).await;

    let own_group = GroupBuilder::new().create(&db).await;
    GroupUserBuilder::new().group(&own_group).user(&user).create(&db).await;

    let read = PermissionBuilder::new()
        .group(&own_group)
        .forum(&forum)
        .permission(AccessLevel::Read)
        .create(&db)
        .await;
    let write = PermissionBuilder::new()
        .group(&own_group)
        .forum(&other_forum)
        .permission(AccessLevel::Write)
        .create(&db)
        .await;
    PermissionBuilder::new()
        .forum(&forum)
        .permission(AccessLevel::Moderate)
        .create(&db)
        .await;

    let expected = permission_ids(&[read, write]);

    let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();
    let mut conn = db.acquire().await.unwrap();

    assert_eq!(expected, permission_ids(&su.permissions));
    assert_eq!(expected, permission_ids(&su.permissions(&mut conn).await.unwrap()));
    assert_eq!(expected, permission_ids(&user.permissions(&mut conn).await.unwrap()));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn confirmation_state(db: PgPool) {
    let now = time::now_utc();

    let pending = UserBuilder::new()
        .unconfirmed()
        .confirmation_sent_at(now)
        .create(&db)
        .await;
    let confirmed = UserBuilder::new()
        .confirmation_sent_at(now)
        .confirmed_at(now)
        .create(&db)
        .await;

    for (user, unconfirmed) in [(pending, true), (confirmed, false)] {
        let su = accounts::get_session_user(user.user_id, &db).await.unwrap().unwrap();

        assert_eq!(unconfirmed, su.unconfirmed, "unconfirmed for {}", user.username);
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn no_session_user_for_inactive_user(db: PgPool) {
    let user = UserBuilder::new().active(false).create(&db).await;
    assert!(accounts::get_session_user(user.user_id, &db).await.unwrap().is_none());
}

fn minutes_ago(minutes: i64) -> jiff::civil::DateTime {
    (Timestamp::now() - SignedDuration::from_mins(minutes))
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_last_visit_resets_last_visit(db: PgPool) {
    let before_11_minutes = minutes_ago(11);
    let user = UserBuilder::new()
        .last_visit(before_11_minutes)
        .inactivity_notification_sent_at(before_11_minutes)
        .create(&db)
        .await;

    let ts = accounts::reset_last_visit(user.user_id, &db)
        .await
        .unwrap()
        .expect("last visit should be updated");

    assert!(ts.to_jiff() > minutes_ago(1), "returned timestamp should be around now");

    let notified: Option<jiff_sqlx::DateTime> =
        sqlx::query_scalar("SELECT inactivity_notification_sent_at FROM users WHERE user_id = $1")
            .bind(user.user_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(notified.is_none(), "inactivity notification should be reset");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reset_last_visit_doesnt_refresh_young(db: PgPool) {
    let before_2_minutes = minutes_ago(2);
    let user = UserBuilder::new().last_visit(before_2_minutes).create(&db).await;

    let rslt = accounts::reset_last_visit(user.user_id, &db).await.unwrap();

    assert!(rslt.is_none(), "young last_visit shouldn't update");
}

async fn group_member(user: &User, permission: AccessLevel, db: &PgPool) {
    let forum = ForumBuilder::new().create(db).await;
    let group = GroupBuilder::new().create(db).await;
    GroupUserBuilder::new().group(&group).user(user).create(db).await;
    PermissionBuilder::new()
        .group(&group)
        .forum(&forum)
        .permission(permission)
        .create(db)
        .await;
}

async fn moderates_any_forum(user: &User, db: &PgPool) -> bool {
    let forums = cf_domains::forums::list_forums(db)
        .await
        .unwrap()
        .into_iter()
        .map(Arc::new)
        .collect::<Vec<_>>();

    accounts::get_session_user(user.user_id, db)
        .await
        .unwrap()
        .unwrap()
        .moderates_any_forum(&forums)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn admins_badge_holders_and_group_moderators_moderate_any_forum(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let badge_holder = UserBuilder::new().create(&db).await;
    give_moderator_badge(&badge_holder, true, &db).await;
    ForumBuilder::new().user_access(AccessLevel::Write).create(&db).await;
    let group_moderator = UserBuilder::new().create(&db).await;
    group_member(&group_moderator, AccessLevel::Moderate, &db).await;

    assert!(moderates_any_forum(&admin, &db).await);
    assert!(moderates_any_forum(&badge_holder, &db).await);
    assert!(moderates_any_forum(&group_moderator, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn writers_and_plain_users_do_not_moderate_any_forum(db: PgPool) {
    let writer = UserBuilder::new().create(&db).await;
    group_member(&writer, AccessLevel::Write, &db).await;
    let plain = UserBuilder::new().create(&db).await;
    let inactive_badge = UserBuilder::new().create(&db).await;
    give_moderator_badge(&inactive_badge, false, &db).await;

    assert!(!moderates_any_forum(&writer, &db).await);
    assert!(!moderates_any_forum(&plain, &db).await);
    assert!(!moderates_any_forum(&inactive_badge, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn badge_holders_without_write_access_do_not_moderate_any_forum(db: PgPool) {
    let badge_holder = UserBuilder::new().create(&db).await;
    give_moderator_badge(&badge_holder, true, &db).await;
    ForumBuilder::new().user_access(AccessLevel::Answer).create(&db).await;

    assert!(!moderates_any_forum(&badge_holder, &db).await);
}
