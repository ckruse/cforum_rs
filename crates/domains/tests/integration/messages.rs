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

use cf_domains::messages::{self, MarkedList, UnreadCount};
use cf_domains::visibility::{Deleted, Visibility};
use cf_fixtures::{
    ForumBuilder, InterestingMessageBuilder, InvisibleThreadBuilder, MessageBuilder, ReadMessageBuilder,
    SubscriptionBuilder, ThreadBuilder, UserBuilder,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

mod create;
mod deletion;
mod image_references;
mod no_answer;
mod versions;
mod votes;

fn visibility(forum_ids: Vec<i64>, user_id: Option<i64>) -> Visibility {
    Visibility {
        forum_ids,
        user_id,
        view_all_forum_ids: vec![],
        deleted: Deleted::Hide,
    }
}

fn hours_ago(hours: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(hours))
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .into()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_for_threads_returns_messages_of_given_threads_in_order(db: PgPool) {
    let first = ThreadBuilder::new().created_at(hours_ago(3)).create(&db).await;
    let answer = MessageBuilder::new()
        .thread(&first)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let second = ThreadBuilder::new().created_at(hours_ago(2)).create(&db).await;
    ThreadBuilder::new().create(&db).await;

    let vis = Visibility::new();
    let messages = messages::list_for_threads(&[first.thread_id, second.thread_id], &vis, &db)
        .await
        .unwrap();

    let ids: Vec<i64> = messages.iter().map(|m| m.message_id).collect();
    assert_eq!(vec![first.message_id, answer.message_id, second.message_id], ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_for_threads_loads_user_states(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().created_at(hours_ago(2)).create(&db).await;
    MessageBuilder::new()
        .thread(&thread)
        .created_at(hours_ago(1))
        .create(&db)
        .await;

    ReadMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;
    SubscriptionBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;
    InterestingMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    let vis = visibility(Vec::new(), Some(user.user_id));
    let messages = messages::list_for_threads(&[thread.thread_id], &vis, &db)
        .await
        .unwrap();

    let root = &messages[0];
    assert!(root.is_read);
    assert!(root.is_subscribed);
    assert!(root.is_interesting);

    let answer = &messages[1];
    assert!(!answer.is_read);
    assert!(!answer.is_subscribed);
    assert!(!answer.is_interesting);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn count_unread_by_forum_counts_only_relevant_unread_messages(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let empty_forum = ForumBuilder::new().create(&db).await;

    let partly_read = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&partly_read)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&partly_read)
        .deleted(true)
        .create(&db)
        .await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(partly_read.message_id)
        .create(&db)
        .await;

    ThreadBuilder::new().forum(&forum).create(&db).await;
    ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;

    let invisible = ThreadBuilder::new().forum(&forum).create(&db).await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&invisible)
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id, empty_forum.forum_id], Some(user.user_id));
    let counts = messages::count_unread_by_forum(&vis, &db).await.unwrap();

    assert_eq!(1, counts.len());
    assert_eq!(
        UnreadCount {
            threads: 2,
            messages: 2
        },
        counts[&forum.forum_id]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn count_unread_by_forum_is_empty_for_anonymous_users(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    ThreadBuilder::new().forum(&forum).create(&db).await;

    let vis = visibility(vec![forum.forum_id], None);
    let counts = messages::count_unread_by_forum(&vis, &db).await.unwrap();

    assert!(counts.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn mark_messages_read_returns_only_newly_marked_ids(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let read = MessageBuilder::new().thread(&thread).create(&db).await;
    let unread = MessageBuilder::new().thread(&thread).create(&db).await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(read.message_id)
        .create(&db)
        .await;

    let marked = messages::mark_messages_read(&[read.message_id, unread.message_id], user.user_id, &db)
        .await
        .unwrap();

    assert_eq!(vec![unread.message_id], marked);
}

async fn subscription_count(db: &PgPool, user_id: i64, message_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM subscriptions WHERE user_id = $1 AND message_id = $2")
        .bind(user_id)
        .bind(message_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn interesting_count(db: &PgPool, user_id: i64, message_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM interesting_messages WHERE user_id = $1 AND message_id = $2")
        .bind(user_id)
        .bind(message_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribe_ignores_duplicates(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().create(&db).await;

    messages::subscribe(user.user_id, message.message_id, &db)
        .await
        .unwrap();
    messages::subscribe(user.user_id, message.message_id, &db)
        .await
        .unwrap();

    assert_eq!(1, subscription_count(&db, user.user_id, message.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unsubscribe_removes_only_own_subscription(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().create(&db).await;
    SubscriptionBuilder::new()
        .user(&user)
        .message(&message)
        .create(&db)
        .await;
    SubscriptionBuilder::new()
        .user(&other)
        .message(&message)
        .create(&db)
        .await;

    messages::unsubscribe(user.user_id, message.message_id, &db)
        .await
        .unwrap();

    assert_eq!(0, subscription_count(&db, user.user_id, message.message_id).await);
    assert_eq!(1, subscription_count(&db, other.user_id, message.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn mark_interesting_ignores_duplicates(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().create(&db).await;

    messages::mark_interesting(user.user_id, message.message_id, &db)
        .await
        .unwrap();
    messages::mark_interesting(user.user_id, message.message_id, &db)
        .await
        .unwrap();

    assert_eq!(1, interesting_count(&db, user.user_id, message.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unmark_interesting_removes_only_own_mark(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().create(&db).await;
    InterestingMessageBuilder::new()
        .user(&user)
        .message(&message)
        .create(&db)
        .await;
    InterestingMessageBuilder::new()
        .user(&other)
        .message(&message)
        .create(&db)
        .await;

    messages::unmark_interesting(user.user_id, message.message_id, &db)
        .await
        .unwrap();

    assert_eq!(0, interesting_count(&db, user.user_id, message.message_id).await);
    assert_eq!(1, interesting_count(&db, other.user_id, message.message_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn interesting_messages_lists_own_visible_marks_newest_first(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().created_at(hours_ago(5)).create(&db).await;

    let older = MessageBuilder::new()
        .thread(&thread)
        .created_at(hours_ago(3))
        .create(&db)
        .await;
    let newer = MessageBuilder::new()
        .thread(&thread)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let deleted = MessageBuilder::new()
        .thread(&thread)
        .deleted(true)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    let marked_by_other = MessageBuilder::new().thread(&thread).create(&db).await;

    for message in [&older, &newer, &deleted] {
        InterestingMessageBuilder::new()
            .user(&user)
            .message(message)
            .create(&db)
            .await;
    }
    InterestingMessageBuilder::new()
        .user(&other)
        .message(&marked_by_other)
        .create(&db)
        .await;

    let vis = visibility(vec![thread.forum_id], Some(user.user_id));
    let mut conn = db.acquire().await.unwrap();
    let page = messages::marked_messages(MarkedList::Interesting, user.user_id, &vis, None, 1, 10, &mut conn)
        .await
        .unwrap()
        .unwrap();

    let ids: Vec<i64> = page.messages.iter().map(|m| m.message.message_id).collect();
    assert_eq!(vec![newer.message_id, older.message_id], ids);
    assert_eq!(2, page.total);
    assert!(page.messages.iter().all(|m| m.message.is_interesting));
    assert!(page.messages.iter().all(|m| m.thread.thread_id == thread.thread_id));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn subscribed_messages_lists_own_visible_subscriptions_newest_first(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().created_at(hours_ago(5)).create(&db).await;

    let older = MessageBuilder::new()
        .thread(&thread)
        .created_at(hours_ago(3))
        .create(&db)
        .await;
    let newer = MessageBuilder::new()
        .thread(&thread)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let deleted = MessageBuilder::new()
        .thread(&thread)
        .deleted(true)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    let subscribed_by_other = MessageBuilder::new().thread(&thread).create(&db).await;

    for message in [&older, &newer, &deleted] {
        SubscriptionBuilder::new()
            .user(&user)
            .message(message)
            .create(&db)
            .await;
    }
    SubscriptionBuilder::new()
        .user(&other)
        .message(&subscribed_by_other)
        .create(&db)
        .await;

    let vis = visibility(vec![thread.forum_id], Some(user.user_id));
    let mut conn = db.acquire().await.unwrap();
    let page = messages::marked_messages(MarkedList::Subscribed, user.user_id, &vis, None, 1, 10, &mut conn)
        .await
        .unwrap()
        .unwrap();

    let ids: Vec<i64> = page.messages.iter().map(|m| m.message.message_id).collect();
    assert_eq!(vec![newer.message_id, older.message_id], ids);
    assert_eq!(2, page.total);
    assert!(page.messages.iter().all(|m| m.message.is_subscribed));
    assert!(page.messages.iter().all(|m| m.thread.thread_id == thread.thread_id));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn mark_all_read_marks_only_relevant_messages_of_given_forums(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let other_forum = ForumBuilder::new().create(&db).await;

    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;
    MessageBuilder::new().thread(&thread).draft(true).create(&db).await;
    ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;
    ThreadBuilder::new().forum(&other_forum).create(&db).await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    let marked = messages::mark_all_read(user.user_id, &[forum.forum_id], &db)
        .await
        .unwrap();

    assert_eq!(1, marked);

    let read: Vec<i64> =
        sqlx::query_scalar("SELECT message_id FROM read_messages WHERE user_id = $1 ORDER BY message_id")
            .bind(user.user_id)
            .fetch_all(&db)
            .await
            .unwrap();

    assert_eq!(vec![thread.message_id, answer.message_id], read);
}
