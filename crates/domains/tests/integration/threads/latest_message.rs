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

use cf_fixtures::{MessageBuilder, ThreadBuilder};
use jiff::civil::date;
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn latest(thread_id: i64, db: &PgPool) -> DateTime {
    sqlx::query_scalar("SELECT latest_message FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn set_latest(thread_id: i64, value: DateTime, db: &PgPool) {
    sqlx::query("UPDATE threads SET latest_message = $2 WHERE thread_id = $1")
        .bind(thread_id)
        .bind(value)
        .execute(db)
        .await
        .unwrap();
}

async fn update_message(sql: &'static str, message_id: i64, db: &PgPool) {
    sqlx::query(sql).bind(message_id).execute(db).await.unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unrelated_message_updates_leave_latest_message_alone(db: PgPool) {
    let thread = ThreadBuilder::new()
        .created_at(date(2020, 1, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .created_at(date(2020, 1, 2).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let sentinel: DateTime = date(1999, 1, 1).at(0, 0, 0, 0).into();
    set_latest(thread.thread_id, sentinel, &db).await;

    update_message("UPDATE messages SET upvotes = upvotes + 1 WHERE message_id = $1", answer.message_id, &db).await;
    update_message("UPDATE messages SET ip = NULL WHERE message_id = $1", answer.message_id, &db).await;
    update_message(
        "UPDATE messages SET deleted = deleted, created_at = created_at WHERE message_id = $1",
        answer.message_id,
        &db,
    )
    .await;

    assert_eq!(sentinel, latest(thread.thread_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn relevant_message_updates_recompute_latest_message(db: PgPool) {
    let thread = ThreadBuilder::new()
        .created_at(date(2020, 1, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .created_at(date(2020, 1, 2).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let root: DateTime = date(2020, 1, 1).at(12, 0, 0, 0).into();
    let newest: DateTime = date(2020, 1, 2).at(12, 0, 0, 0).into();

    update_message("UPDATE messages SET deleted = true WHERE message_id = $1", answer.message_id, &db).await;
    assert_eq!(root, latest(thread.thread_id, &db).await);

    update_message("UPDATE messages SET deleted = false WHERE message_id = $1", answer.message_id, &db).await;
    assert_eq!(newest, latest(thread.thread_id, &db).await);

    update_message(
        "UPDATE messages SET created_at = '2020-01-03 12:00:00' WHERE message_id = $1",
        answer.message_id,
        &db,
    )
    .await;
    assert_eq!(DateTime::from(date(2020, 1, 3).at(12, 0, 0, 0)), latest(thread.thread_id, &db).await);

    update_message("DELETE FROM messages WHERE message_id = $1", answer.message_id, &db).await;
    assert_eq!(root, latest(thread.thread_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moving_a_message_recomputes_both_threads(db: PgPool) {
    let source = ThreadBuilder::new()
        .created_at(date(2020, 1, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let target = ThreadBuilder::new()
        .created_at(date(2020, 1, 1).at(13, 0, 0, 0))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&source)
        .created_at(date(2020, 1, 5).at(12, 0, 0, 0))
        .create(&db)
        .await;

    sqlx::query("UPDATE messages SET thread_id = $2 WHERE message_id = $1")
        .bind(answer.message_id)
        .bind(target.thread_id)
        .execute(&db)
        .await
        .unwrap();

    assert_eq!(DateTime::from(date(2020, 1, 1).at(12, 0, 0, 0)), latest(source.thread_id, &db).await);
    assert_eq!(DateTime::from(date(2020, 1, 5).at(12, 0, 0, 0)), latest(target.thread_id, &db).await);
}
