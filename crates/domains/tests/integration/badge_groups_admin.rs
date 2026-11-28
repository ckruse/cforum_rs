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
use cf_domains::badges::{self, BadgeGroupData};
use cf_domains::effects::Effects;
use cf_domains::page_cache::Site;
use cf_fixtures::{BadgeBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn data(name: &str, badge_ids: Vec<i64>) -> BadgeGroupData {
    BadgeGroupData {
        name: name.to_owned(),
        badge_ids,
    }
}

fn name_errors(err: CoreError) -> Vec<String> {
    let CoreError::Validation(errors) = err else {
        panic!("expected validation error, got {err:?}");
    };

    errors.get("name").into_iter().map(str::to_owned).collect()
}

async fn audit_acts(db: &PgPool, badge_group_id: i64) -> Vec<String> {
    sqlx::query_scalar("SELECT act FROM auditing WHERE relation = 'badge_groups' AND relid = $1 ORDER BY auditing_id")
        .bind(badge_group_id)
        .fetch_all(db)
        .await
        .unwrap()
}

fn help_changed() -> Effects {
    Effects::new().page(Site::Forum, "/help")
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_badge_group_stores_name_badges_and_audit(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let first = BadgeBuilder::new().create(&db).await;
    let second = BadgeBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let input = data(" Schreibrechte ", vec![second.badge_id, first.badge_id, second.badge_id, 999_999]);
    let (group, effects) = badges::create_badge_group(&input, admin.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!("Schreibrechte", group.name);
    assert_eq!(help_changed(), effects);
    assert_eq!(
        vec![first.badge_id, second.badge_id],
        badges::list_group_badge_ids(group.badge_group_id, &db).await.unwrap()
    );
    assert_eq!(vec!["create".to_owned()], audit_acts(&db, group.badge_group_id).await);

    let contents: serde_json::Value =
        sqlx::query_scalar("SELECT contents::jsonb FROM auditing WHERE relation = 'badge_groups' AND relid = $1")
            .bind(group.badge_group_id)
            .fetch_one(&db)
            .await
            .unwrap();

    assert_eq!(serde_json::json!([first.badge_id, second.badge_id]), contents["badge_ids"]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_badge_group_rejects_blank_and_duplicate_names(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let err = badges::create_badge_group(&data("  ", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(vec!["Bitte geben Sie einen Namen an!".to_owned()], name_errors(err));

    let _ = badges::create_badge_group(&data("Schreibrechte", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap();

    let err = badges::create_badge_group(&data("SCHREIBRECHTE", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(vec!["Es gibt bereits eine Medaillen-Gruppe mit diesem Namen!".to_owned()], name_errors(err));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_badge_group_replaces_badges(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let first = BadgeBuilder::new().create(&db).await;
    let second = BadgeBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let (group, _) = badges::create_badge_group(&data("Alt", vec![first.badge_id]), admin.user_id, &mut conn)
        .await
        .unwrap();

    let (updated, effects) =
        badges::update_badge_group(group.badge_group_id, &data("Neu", vec![second.badge_id]), admin.user_id, &mut conn)
            .await
            .unwrap()
            .unwrap();

    assert_eq!("Neu", updated.name);
    assert_eq!(help_changed(), effects);
    assert_eq!(vec![second.badge_id], badges::list_group_badge_ids(group.badge_group_id, &db).await.unwrap());
    assert_eq!(vec!["create".to_owned(), "update".to_owned()], audit_acts(&db, group.badge_group_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_badge_group_keeps_own_name_and_rejects_others(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let (group, _) = badges::create_badge_group(&data("Eins", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap();

    let _ = badges::create_badge_group(&data("Zwei", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap();

    let kept = badges::update_badge_group(group.badge_group_id, &data("eins", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!("eins", kept.0.name);

    let err = badges::update_badge_group(group.badge_group_id, &data("zwei", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(vec!["Es gibt bereits eine Medaillen-Gruppe mit diesem Namen!".to_owned()], name_errors(err));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_missing_badge_group_returns_none(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let result = badges::update_badge_group(999_999, &data("Weg", Vec::new()), admin.user_id, &mut conn)
        .await
        .unwrap();

    assert!(result.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_badge_group_keeps_badges(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let badge = BadgeBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let (group, _) = badges::create_badge_group(&data("Weg", vec![badge.badge_id]), admin.user_id, &mut conn)
        .await
        .unwrap();

    let (deleted, effects) = badges::delete_badge_group(group.badge_group_id, admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(group.badge_group_id, deleted.badge_group_id);
    assert_eq!(help_changed(), effects);
    assert!(
        badges::get_badge_group(group.badge_group_id, &db)
            .await
            .unwrap()
            .is_none()
    );
    assert!(badges::get_badge(badge.badge_id, &db).await.unwrap().is_some());
    assert_eq!(vec!["create".to_owned(), "destroy".to_owned()], audit_acts(&db, group.badge_group_id).await);

    let missing = badges::delete_badge_group(group.badge_group_id, admin.user_id, &mut conn)
        .await
        .unwrap();

    assert!(missing.is_none());
}
