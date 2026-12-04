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

use cf_domains::accounts::User;
use cf_domains::groups::AccessLevel;
use cf_domains::messages::Message;
use cf_domains::messages::jobs::NotifyNewMessageJob;
use cf_fixtures::{ForumBuilder, MessageBuilder, SubscriptionBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn answer(pool: &PgPool, parent: &Message, author: &User) -> Message {
    MessageBuilder::new()
        .parent(parent)
        .user_id(author.user_id)
        .author(&author.username)
        .subject("Flexbox")
        .create(pool)
        .await
}

async fn notifications(pool: &PgPool) -> Vec<(i64, String)> {
    sqlx::query_as("SELECT recipient_id, otype FROM notifications ORDER BY recipient_id, otype")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn notifies_subscribers_of_all_ancestors(pool: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&pool)
        .await;
    let root_author = UserBuilder::new().username("root").create(&pool).await;
    let parent_author = UserBuilder::new().username("parent").create(&pool).await;
    let author = UserBuilder::new().username("author").create(&pool).await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().user_id(root_author.user_id))
        .create(&pool)
        .await;
    let parent = MessageBuilder::new()
        .thread(&thread)
        .user_id(parent_author.user_id)
        .create(&pool)
        .await;
    let message = answer(&pool, &parent, &author).await;

    SubscriptionBuilder::new()
        .user(&root_author)
        .message_id(thread.message_id)
        .create(&pool)
        .await;
    SubscriptionBuilder::new()
        .user(&parent_author)
        .message(&parent)
        .create(&pool)
        .await;
    SubscriptionBuilder::new()
        .user(&author)
        .message(&parent)
        .create(&pool)
        .await;

    let state = cf_fixtures::app_state(pool.clone()).await;

    NotifyNewMessageJob {
        message_id: message.message_id,
    }
    .execute(state, &cf_fixtures::job_model::<NotifyNewMessageJob>())
    .await
    .expect("notifications should be created");

    let mut expected = vec![
        (root_author.user_id, "message:create-activity".to_owned()),
        (parent_author.user_id, "message:create-answer".to_owned()),
    ];
    expected.sort();

    assert_eq!(expected, notifications(&pool).await);
}
