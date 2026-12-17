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

use cf_domains::accounts::CleanupUnconfirmedUsersJob;
use cf_fixtures::UserBuilder;
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{days_ago, queued_deletions};

async fn in_deletion(user_id: i64, db: &PgPool) -> bool {
    sqlx::query_scalar("SELECT in_deletion FROM users WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn run(db: &PgPool) {
    CleanupUnconfirmedUsersJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<CleanupUnconfirmedUsersJob>())
        .await
        .expect("job should succeed");
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn marks_only_old_unconfirmed_users(db: PgPool) {
    let old = UserBuilder::new()
        .unconfirmed()
        .created_at(days_ago(3))
        .create(&db)
        .await;
    let young = UserBuilder::new()
        .unconfirmed()
        .created_at(days_ago(1))
        .create(&db)
        .await;
    let protected = UserBuilder::new()
        .unconfirmed()
        .protected(true)
        .created_at(days_ago(3))
        .create(&db)
        .await;
    let confirmed = UserBuilder::new().created_at(days_ago(3)).create(&db).await;

    run(&db).await;

    assert!(in_deletion(old.user_id, &db).await);
    assert!(!in_deletion(young.user_id, &db).await);
    assert!(!in_deletion(protected.user_id, &db).await);
    assert!(!in_deletion(confirmed.user_id, &db).await);
    assert_eq!(vec![old.user_id], queued_deletions(&db).await);

    let audits: Vec<(i64, String, Option<i64>)> =
        sqlx::query_as("SELECT relid, act, user_id FROM auditing WHERE relation = 'users'")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(vec![(old.user_id, "autodestroy".to_owned(), None)], audits);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn second_run_does_not_enqueue_again(db: PgPool) {
    let old = UserBuilder::new()
        .unconfirmed()
        .created_at(days_ago(3))
        .create(&db)
        .await;

    run(&db).await;
    run(&db).await;

    assert_eq!(vec![old.user_id], queued_deletions(&db).await);
}
