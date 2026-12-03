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
use cf_core::validations::FieldErrors;
use cf_domains::advent::{self, DayData};
use cf_domains::effects::Effects;
use cf_domains::page_cache::Site;
use cf_fixtures::{AdventDayBuilder, UserBuilder};
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn data(date: &str, user: &str, author: &str) -> DayData {
    DayData {
        date: date.to_owned(),
        user: user.to_owned(),
        author: author.to_owned(),
        subject: "Türchen".to_owned(),
        link: String::new(),
        content: "Inhalt".to_owned(),
    }
}

fn validation_errors(err: CoreError) -> FieldErrors {
    let CoreError::Validation(errors) = err else {
        panic!("expected validation error, got {err:?}");
    };

    errors
}

async fn audit_acts(db: &PgPool, day_id: i64) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT act FROM auditing WHERE relation = 'advent_calendar_days' AND relid = $1 ORDER BY auditing_id",
    )
    .bind(day_id)
    .fetch_all(db)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_day_uses_the_chosen_user_as_author_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let author = UserBuilder::new().username("Wichtel").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let (day, effects) = advent::create_day(&data("2026-12-03", "wichtel", "überschrieben"), admin.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(date(2026, 12, 3), day.date.to_jiff());
    assert_eq!("Wichtel", day.author);
    assert_eq!(Some(author.user_id), day.user_id);
    assert_eq!(None, day.link);
    assert_eq!(vec!["create".to_owned()], audit_acts(&db, day.id).await);
    assert_eq!(Effects::new().page(Site::Forum, "/"), effects);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_day_validates_input(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let input = DayData {
        subject: " ".to_owned(),
        link: "javascript:alert(1)".to_owned(),
        content: String::new(),
        ..data("2026-12-25", "", "")
    };

    let errors = validation_errors(advent::create_day(&input, admin.user_id, &mut conn).await.unwrap_err());

    assert_eq!(vec!["Das Datum muss zwischen dem 1. und dem 24. Dezember liegen!"], errors.get("date"));
    assert_eq!(vec!["Bitte geben Sie einen Autor an!"], errors.get("author"));
    assert_eq!(vec!["Bitte geben Sie einen Betreff an!"], errors.get("subject"));
    assert_eq!(vec!["Der Link muss eine http(s)-Adresse sein!"], errors.get("link"));
    assert_eq!(vec!["Bitte geben Sie einen Inhalt an!"], errors.get("content"));

    let errors = validation_errors(
        advent::create_day(&data("2026-12-01", "niemand", ""), admin.user_id, &mut conn)
            .await
            .unwrap_err(),
    );

    assert_eq!(vec!["Diesen Benutzer gibt es nicht!"], errors.get("user"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_day_rejects_a_taken_date(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    AdventDayBuilder::new().date(date(2026, 12, 5)).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let err = advent::create_day(&data("2026-12-05", "", "Jemand"), admin.user_id, &mut conn)
        .await
        .unwrap_err();

    assert_eq!(vec!["Für dieses Datum gibt es bereits einen Eintrag!"], validation_errors(err).get("date"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_day_keeps_its_own_date_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let day = AdventDayBuilder::new().date(date(2026, 12, 7)).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let input = DayData {
        link: " https://example.org/ ".to_owned(),
        ..data("2026-12-07", "", " Jemand ")
    };

    let (updated, _) = advent::update_day(day.id, &input, admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!("Jemand", updated.author);
    assert_eq!(None, updated.user_id);
    assert_eq!(Some("https://example.org/".to_owned()), updated.link);
    assert_eq!(vec!["update".to_owned()], audit_acts(&db, day.id).await);
}
