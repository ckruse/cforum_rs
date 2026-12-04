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

use cf_core::CoreError;
use cf_domains::effects::Effects;
use cf_domains::groups::{self, AccessLevel, GroupData, PermissionRow};
use cf_domains::live::Affected;
use cf_domains::page_cache::Site;
use cf_fixtures::{ForumBuilder, GroupBuilder, GroupUserBuilder, PermissionBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn row(forum_id: i64, permission: &str) -> PermissionRow {
    PermissionRow {
        forum_id: forum_id.to_string(),
        permission: permission.to_owned(),
    }
}

async fn assignments(db: &PgPool, group_id: i64) -> (Vec<i64>, Vec<(i64, String)>) {
    let members = sqlx::query_scalar("SELECT user_id FROM groups_users WHERE group_id = $1 ORDER BY user_id")
        .bind(group_id)
        .fetch_all(db)
        .await
        .unwrap();

    let permissions = sqlx::query_as(
        "SELECT forum_id, permission FROM forums_groups_permissions WHERE group_id = $1 ORDER BY forum_id, permission",
    )
    .bind(group_id)
    .fetch_all(db)
    .await
    .unwrap();

    (members, permissions)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_group_stores_members_permissions_and_audit(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let rey = UserBuilder::new().username("Rey").create(&db).await;
    let finn = UserBuilder::new().username("Finn").create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;

    let data = GroupData {
        name: " Moderatoren ".to_owned(),
        user_ids: vec![finn.user_id, rey.user_id, finn.user_id],
        permissions: vec![row(forum.forum_id, "moderate")],
    };

    let mut conn = db.acquire().await.unwrap();
    let (group, effects) = groups::create_group(&data, admin.user_id, &mut conn).await.unwrap();

    assert_eq!("Moderatoren", group.name);
    assert_eq!(
        (vec![rey.user_id, finn.user_id], vec![(forum.forum_id, "moderate".to_owned())]),
        assignments(&db, group.group_id).await
    );
    assert_eq!(
        Effects::new()
            .access_changed(Affected::Users(vec![rey.user_id, finn.user_id]))
            .page(Site::Forum, "/help"),
        effects
    );

    let contents: serde_json::Value =
        sqlx::query_scalar("SELECT contents FROM auditing WHERE relation = 'groups' AND relid = $1 AND act = 'create'")
            .bind(group.group_id)
            .fetch_one(&db)
            .await
            .unwrap();

    assert_eq!(serde_json::json!([rey.user_id, finn.user_id]), contents["user_ids"]);
    assert_eq!(serde_json::json!("moderate"), contents["permissions"][0]["permission"]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_group_rejects_taken_name_and_invalid_permissions(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let other = ForumBuilder::new().create(&db).await;
    GroupBuilder::new().name("Moderatoren").create(&db).await;

    let data = GroupData {
        name: "Moderatoren".to_owned(),
        user_ids: vec![-1],
        permissions: vec![
            row(forum.forum_id, AccessLevel::None.as_str()),
            row(other.forum_id, "read"),
            row(other.forum_id, "write"),
        ],
    };

    let mut conn = db.acquire().await.unwrap();

    let Err(CoreError::Validation(errors)) = groups::create_group(&data, admin.user_id, &mut conn).await else {
        panic!("expected validation errors");
    };

    assert_eq!(vec!["Es gibt bereits eine Gruppe mit diesem Namen!"], errors.get("name"));
    assert!(errors.get("members").is_empty());
    assert_eq!(
        vec![
            "Bitte wählen Sie für jedes Forum ein gültiges Recht aus!",
            "Jedes Forum darf nur einmal vorkommen!"
        ],
        errors.get("permissions")
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_group_replaces_assignments_and_affects_old_and_new_members(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let rey = UserBuilder::new().create(&db).await;
    let finn = UserBuilder::new().username("Finn").create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let group = GroupBuilder::new().create(&db).await;
    GroupUserBuilder::new().group(&group).user(&rey).create(&db).await;
    PermissionBuilder::new()
        .group(&group)
        .forum(&forum)
        .permission(AccessLevel::Write)
        .create(&db)
        .await;

    let data = GroupData {
        name: "Leser".to_owned(),
        user_ids: vec![finn.user_id],
        permissions: vec![row(forum.forum_id, "read")],
    };

    let mut conn = db.acquire().await.unwrap();
    let (updated, effects) = groups::update_group(group.group_id, &data, admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!("Leser", updated.name);
    assert_eq!((vec![finn.user_id], vec![(forum.forum_id, "read".to_owned())]), assignments(&db, group.group_id).await);

    assert_eq!(
        Effects::new()
            .access_changed(Affected::Users(vec![rey.user_id, finn.user_id]))
            .page(Site::Forum, "/help"),
        effects
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_group_removes_assignments_and_affects_members(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let rey = UserBuilder::new().create(&db).await;
    let group = GroupBuilder::new().create(&db).await;
    GroupUserBuilder::new().group(&group).user(&rey).create(&db).await;
    PermissionBuilder::new().group(&group).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let (_, effects) = groups::delete_group(group.group_id, admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        Effects::new()
            .access_changed(Affected::Users(vec![rey.user_id]))
            .page(Site::Forum, "/help"),
        effects
    );
    assert_eq!((Vec::new(), Vec::new()), assignments(&db, group.group_id).await);
    assert!(groups::get_group(group.group_id, &db).await.unwrap().is_none());
}
