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

use cf_domains::messages::update;
use cf_fixtures::{MessageBuilder, MessageVersionBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_version_removes_only_that_version_and_audits(db: PgPool) {
    let admin = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let kept = MessageVersionBuilder::new().message(&message).create(&db).await;
    let deleted = MessageVersionBuilder::new().message(&message).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    update::delete_version(&deleted, admin.user_id, &mut conn)
        .await
        .unwrap();

    let remaining: Vec<i64> = sqlx::query_scalar("SELECT message_version_id FROM message_versions")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(remaining, vec![kept.message_version_id]);

    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM auditing WHERE relation = 'message_versions' AND relid = $1 AND act = 'destroy'",
    )
    .bind(deleted.message_version_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(audits, 1);
}
