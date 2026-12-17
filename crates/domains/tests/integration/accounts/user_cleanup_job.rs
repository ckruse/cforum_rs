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

use cf_domains::accounts::UserCleanupJob;
use cf_fixtures::{MessageBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{days_ago, queued_deletions};

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deletes_users_without_messages_and_users_ignoring_the_warning(db: PgPool) {
    let without_messages = UserBuilder::new().last_visit(days_ago(31)).create(&db).await;
    let warned_long_ago = UserBuilder::new()
        .last_visit(days_ago(400))
        .inactivity_notification_sent_at(days_ago(31))
        .create(&db)
        .await;
    let with_message = UserBuilder::new().last_visit(days_ago(31)).create(&db).await;
    UserBuilder::new().last_visit(days_ago(10)).create(&db).await;
    UserBuilder::new()
        .admin(true)
        .last_visit(days_ago(31))
        .create(&db)
        .await;
    let warned_recently = UserBuilder::new()
        .last_visit(days_ago(400))
        .inactivity_notification_sent_at(days_ago(10))
        .create(&db)
        .await;

    UserBuilder::new()
        .protected(true)
        .last_visit(days_ago(400))
        .inactivity_notification_sent_at(days_ago(31))
        .create(&db)
        .await;

    for user in [&warned_long_ago, &with_message, &warned_recently] {
        MessageBuilder::new().user_id(user.user_id).create(&db).await;
    }

    UserCleanupJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<UserCleanupJob>())
        .await
        .expect("job should succeed");

    assert_eq!(vec![without_messages.user_id, warned_long_ago.user_id], queued_deletions(&db).await);
}
