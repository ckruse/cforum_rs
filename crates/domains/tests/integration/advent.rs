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

use cf_domains::advent;
use cf_fixtures::AdventDayBuilder;
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_years_returns_distinct_years_ascending(db: PgPool) {
    AdventDayBuilder::new().date(date(2025, 12, 2)).create(&db).await;
    AdventDayBuilder::new().date(date(2019, 12, 1)).create(&db).await;
    AdventDayBuilder::new().date(date(2025, 12, 1)).create(&db).await;

    assert_eq!(vec![2019, 2025], advent::list_years(&db).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn exists_between_checks_the_inclusive_date_range(db: PgPool) {
    AdventDayBuilder::new().date(date(2025, 12, 3)).create(&db).await;

    assert!(
        advent::exists_between(date(2025, 12, 3), date(2025, 12, 3), &db)
            .await
            .unwrap()
    );
    assert!(
        !advent::exists_between(date(2025, 12, 5), date(2025, 12, 5), &db)
            .await
            .unwrap()
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_days_returns_only_the_requested_year_ordered_by_date(db: PgPool) {
    AdventDayBuilder::new()
        .date(date(2025, 12, 24))
        .subject("Heiligabend")
        .create(&db)
        .await;
    AdventDayBuilder::new()
        .date(date(2025, 12, 1))
        .subject("Erster")
        .create(&db)
        .await;
    AdventDayBuilder::new()
        .date(date(2026, 12, 1))
        .subject("Nächstes Jahr")
        .create(&db)
        .await;

    let subjects = advent::list_days(2025, &db)
        .await
        .unwrap()
        .into_iter()
        .map(|day| day.subject)
        .collect::<Vec<_>>();

    assert_eq!(vec!["Erster", "Heiligabend"], subjects);
}
