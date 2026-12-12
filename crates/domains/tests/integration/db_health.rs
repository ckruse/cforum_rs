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

use cf_domains::db_health;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn overview_queries_run_on_a_fresh_database(db: PgPool) {
    let stats = db_health::database_stats(&db).await.unwrap();
    let sequences = db_health::sequences(&db).await.unwrap();

    assert!(stats.size_bytes > 0);
    assert!(sequences.iter().any(|sequence| sequence.name == "users_user_id_seq"));
    assert!(!db_health::pg_stat_statements_available(&db).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn table_queries_run_on_a_fresh_database(db: PgPool) {
    let tables = db_health::tables(&db).await.unwrap();
    let estimates = db_health::bloat_estimates(&db).await.unwrap();

    assert!(tables.iter().any(|table| table.name == "users"));
    assert!(estimates.iter().any(|estimate| estimate.name == "users"));
    assert!(db_health::table_exists("users", &db).await.unwrap());
    assert!(!db_health::table_exists("pg_class", &db).await.unwrap());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unused_and_redundant_indexes_are_detected(db: PgPool) {
    sqlx::raw_sql(
        "CREATE TABLE health_check (a int, b int);
         CREATE INDEX health_check_a_idx ON health_check (a);
         CREATE INDEX health_check_a_b_idx ON health_check (a, b);",
    )
    .execute(&db)
    .await
    .unwrap();

    let indexes = db_health::indexes(&db).await.unwrap();
    let redundant = db_health::redundant_indexes(&db).await.unwrap();

    let unused = indexes
        .iter()
        .find(|index| index.index_name == "health_check_a_idx")
        .unwrap();
    assert!(unused.is_unused());

    let redundant = redundant
        .iter()
        .find(|index| index.table_name == "health_check")
        .unwrap();
    assert_eq!(
        ("health_check_a_idx", "health_check_a_b_idx"),
        (redundant.index_name.as_str(), redundant.covered_by.as_str())
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn activity_and_warnings_run_on_a_fresh_database(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();

    db_health::sessions(&mut *conn).await.unwrap();

    assert_eq!(Vec::<db_health::Warning>::new(), db_health::warnings(&mut conn).await.unwrap());
}
