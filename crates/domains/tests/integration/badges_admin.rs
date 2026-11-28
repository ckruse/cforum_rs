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
use cf_domains::badges::{self, BadgeData, BadgeMedalType, BadgeType, DeletedBadge};
use cf_domains::effects::Effects;
use cf_domains::live::Affected;
use cf_domains::page_cache::Site;
use cf_fixtures::{BadgeBuilder, BadgeUserBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn data(name: &str, slug: &str, badge_type: &str) -> BadgeData {
    BadgeData {
        name: name.to_owned(),
        slug: slug.to_owned(),
        badge_type: badge_type.to_owned(),
        ..BadgeData::default()
    }
}

fn validation_fields(err: CoreError) -> Vec<(String, Vec<String>)> {
    let CoreError::Validation(errors) = err else {
        panic!("expected validation error, got {err:?}");
    };

    [
        "name",
        "slug",
        "order",
        "score_needed",
        "badge_medal_type",
        "badge_type",
    ]
    .into_iter()
    .map(|field| (field.to_owned(), errors.get(field).into_iter().map(str::to_owned).collect::<Vec<_>>()))
    .filter(|(_, messages)| !messages.is_empty())
    .collect()
}

async fn audit_acts(db: &PgPool, badge_id: i64) -> Vec<String> {
    sqlx::query_scalar("SELECT act FROM auditing WHERE relation = 'badges' AND relid = $1 ORDER BY auditing_id")
        .bind(badge_id)
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_badge_stores_fields_and_audit(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let input = BadgeData {
        name: " Helferlein ".to_owned(),
        slug: "helferlein".to_owned(),
        order: "5".to_owned(),
        score_needed: "250".to_owned(),
        badge_medal_type: "gold".to_owned(),
        badge_type: "custom".to_owned(),
        description: " Hilft gern. ".to_owned(),
    };

    let badge = badges::create_badge(&input, admin.user_id, &mut conn).await.unwrap();

    assert_eq!("Helferlein", badge.name);
    assert_eq!("helferlein", badge.slug);
    assert_eq!(5, badge.order);
    assert_eq!(Some(250), badge.score_needed);
    assert_eq!(BadgeMedalType::Gold, badge.badge_medal_type);
    assert_eq!(BadgeType::Custom, badge.badge_type);
    assert_eq!(Some("Hilft gern.".to_owned()), badge.description);
    assert_eq!(vec!["create".to_owned()], audit_acts(&db, badge.badge_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_badge_rejects_invalid_input(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let input = BadgeData {
        name: " ".to_owned(),
        slug: "mit leerzeichen".to_owned(),
        order: "-1".to_owned(),
        score_needed: "viel".to_owned(),
        badge_medal_type: "platin".to_owned(),
        badge_type: "magic".to_owned(),
        description: String::new(),
    };

    let err = badges::create_badge(&input, admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(
        vec![
            "name".to_owned(),
            "slug".to_owned(),
            "order".to_owned(),
            "score_needed".to_owned(),
            "badge_medal_type".to_owned(),
            "badge_type".to_owned(),
        ],
        validation_fields(err)
            .into_iter()
            .map(|(field, _)| field)
            .collect::<Vec<_>>()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_badge_rejects_taken_slug_and_unique_type_but_allows_multiple_custom(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    BadgeBuilder::new()
        .slug("vergeben")
        .badge_type(BadgeType::Retag)
        .create(&db)
        .await;
    BadgeBuilder::new()
        .slug("eigene")
        .badge_type(BadgeType::Custom)
        .create(&db)
        .await;
    let mut conn = db.acquire().await.unwrap();

    let err = badges::create_badge(&data("Neu", "vergeben", "retag"), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(
        vec![
            ("slug".to_owned(), vec!["Es gibt bereits eine Medaille mit diesem Slug!".to_owned()]),
            ("badge_type".to_owned(), vec!["Es gibt bereits eine Medaille dieser Art!".to_owned()]),
        ],
        validation_fields(err)
    );

    let badge = badges::create_badge(&data("Noch eine", "noch-eine", "custom"), admin.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(BadgeType::Custom, badge.badge_type);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_badge_changes_fields_and_invalidates_holders(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let rey = UserBuilder::new().create(&db).await;
    let badge = BadgeBuilder::new().slug("alt").name("Alt").create(&db).await;
    BadgeUserBuilder::new().user(&rey).badge(&badge).create(&db).await;
    BadgeUserBuilder::new().user(&rey).badge(&badge).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let (updated, effects) =
        badges::update_badge(badge.badge_id, &data("Neu", "neu", "edit_answer"), admin.user_id, &mut conn)
            .await
            .unwrap()
            .unwrap();

    assert_eq!("Neu", updated.name);
    assert_eq!("neu", updated.slug);
    assert_eq!(BadgeType::EditAnswer, updated.badge_type);
    assert_eq!(
        Effects::new()
            .access_changed(Affected::Users(vec![rey.user_id]))
            .page(Site::Forum, "/help"),
        effects
    );
    assert_eq!(vec!["update".to_owned()], audit_acts(&db, badge.badge_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_badge_keeps_own_slug_and_type(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let badge = BadgeBuilder::new()
        .slug("eigen")
        .badge_type(BadgeType::Retag)
        .create(&db)
        .await;
    let mut conn = db.acquire().await.unwrap();

    let result = badges::update_badge(badge.badge_id, &data("Umbenannt", "eigen", "retag"), admin.user_id, &mut conn)
        .await
        .unwrap();

    assert!(result.is_some());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_system_badge_keeps_slug_and_type_fixed(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let badge = BadgeBuilder::new()
        .slug("retag")
        .badge_type(BadgeType::Retag)
        .create(&db)
        .await;
    let mut conn = db.acquire().await.unwrap();

    let err = badges::update_badge(badge.badge_id, &data("Retagger", "anders", "custom"), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(
        vec!["slug".to_owned(), "badge_type".to_owned()],
        validation_fields(err)
            .into_iter()
            .map(|(field, _)| field)
            .collect::<Vec<_>>()
    );

    let (updated, _) =
        badges::update_badge(badge.badge_id, &data("Retagger", "retag", "retag"), admin.user_id, &mut conn)
            .await
            .unwrap()
            .unwrap();

    assert_eq!("Retagger", updated.name);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_missing_badge_returns_none(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let result = badges::update_badge(4711, &data("Neu", "neu", "custom"), admin.user_id, &mut conn)
        .await
        .unwrap();

    assert!(result.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_badge_removes_grants_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let rey = UserBuilder::new().create(&db).await;
    let badge = BadgeBuilder::new().slug("weg").create(&db).await;
    BadgeUserBuilder::new().user(&rey).badge(&badge).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    assert_eq!(1, badges::badge_holder_count(badge.badge_id, &db).await.unwrap());

    let Some(DeletedBadge::Deleted(deleted, effects)) = badges::delete_badge(badge.badge_id, admin.user_id, &mut conn)
        .await
        .unwrap()
    else {
        panic!("badge was not deleted");
    };

    assert_eq!(badge.badge_id, deleted.badge_id);
    assert_eq!(
        Effects::new()
            .access_changed(Affected::Users(vec![rey.user_id]))
            .page(Site::Forum, "/help"),
        effects
    );

    let grants: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM badges_users WHERE badge_id = $1")
        .bind(badge.badge_id)
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!(0, grants);
    assert_eq!(vec!["destroy".to_owned()], audit_acts(&db, badge.badge_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_system_badge_is_refused(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let badge = BadgeBuilder::new().slug("yearling").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let result = badges::delete_badge(badge.badge_id, admin.user_id, &mut conn)
        .await
        .unwrap();

    assert!(matches!(result, Some(DeletedBadge::System(_))));
    assert!(badges::get_badge(badge.badge_id, &db).await.unwrap().is_some());
    assert!(audit_acts(&db, badge.badge_id).await.is_empty());
}
