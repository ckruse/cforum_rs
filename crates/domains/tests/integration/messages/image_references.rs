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

use cf_domains::messages;
use cf_fixtures::{MediumBuilder, MessageBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn references(db: &PgPool) -> Vec<(i64, i64)> {
    sqlx::query_as("SELECT message_id, medium_id FROM messages_media ORDER BY message_id, medium_id")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn adds_references_to_known_media(pool: PgPool) {
    let thread = ThreadBuilder::new().create(&pool).await;
    let first = MediumBuilder::new().filename("a.png").create(&pool).await.medium_id;
    let second = MediumBuilder::new().filename("b.png").create(&pool).await.medium_id;

    let filenames = ["a.png", "b.png", "a.png", "unknown.png"].map(String::from);
    messages::add_image_references(thread.message_id, &filenames, &pool)
        .await
        .unwrap();

    assert_eq!(vec![(thread.message_id, first), (thread.message_id, second)], references(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deletes_references_of_one_message(pool: PgPool) {
    let thread = ThreadBuilder::new().create(&pool).await;
    let other = MessageBuilder::new().thread(&thread).create(&pool).await;
    let medium_id = MediumBuilder::new().filename("a.png").create(&pool).await.medium_id;
    let filenames = ["a.png".to_owned()];

    messages::add_image_references(thread.message_id, &filenames, &pool)
        .await
        .unwrap();
    messages::add_image_references(other.message_id, &filenames, &pool)
        .await
        .unwrap();

    messages::delete_image_references(thread.message_id, &pool)
        .await
        .unwrap();

    assert_eq!(vec![(other.message_id, medium_id)], references(&pool).await);
}
