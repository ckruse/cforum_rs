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

use cf_domains::accounts::RecalculateActivityJob;
use cf_fixtures::{MessageBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn activity(user_id: i64, db: &PgPool) -> i32 {
    sqlx::query_scalar("SELECT activity FROM users WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn drafts_do_not_count_towards_activity(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let draft = MessageBuilder::new()
        .user_id(user.user_id)
        .draft(true)
        .create(&db)
        .await;

    assert_eq!(activity(user.user_id, &db).await, 0);

    sqlx::query("UPDATE messages SET draft = false WHERE message_id = $1")
        .bind(draft.message_id)
        .execute(&db)
        .await
        .unwrap();

    assert_eq!(activity(user.user_id, &db).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unrelated_message_updates_leave_activity_alone(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(user.user_id).create(&db).await;

    sqlx::query("UPDATE users SET activity = 42 WHERE user_id = $1")
        .bind(user.user_id)
        .execute(&db)
        .await
        .unwrap();

    sqlx::query("UPDATE messages SET upvotes = upvotes + 1 WHERE message_id = $1")
        .bind(message.message_id)
        .execute(&db)
        .await
        .unwrap();

    assert_eq!(activity(user.user_id, &db).await, 42);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn recalculate_job_resets_stale_activity(db: PgPool) {
    let user = UserBuilder::new().activity(5).create(&db).await;

    RecalculateActivityJob
        .execute(
            cf_fixtures::app_state(db.clone()).await,
            &cf_fixtures::job_model::<RecalculateActivityJob>(),
        )
        .await
        .unwrap();

    assert_eq!(activity(user.user_id, &db).await, 0);
}
