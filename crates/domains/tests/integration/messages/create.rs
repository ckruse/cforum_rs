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

use cf_core::CoreError;
use cf_domains::accounts::User;
use cf_domains::messages::create::{self, Answered, CreateOptions, NewMessage};
use cf_domains::messages::{Message, MessageRef, deletion};
use cf_domains::settings::Autosubscribe;
use cf_domains::tags::ResolvedTags;
use cf_domains::threads::{Thread, ThreadQuery, moderation};
use cf_fixtures::{ForumBuilder, MessageBuilder, OptionsBuilder, SubscriptionBuilder, ThreadBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::locate;

async fn thread_with_answer(db: &PgPool) -> (Thread, Message) {
    let thread = ThreadBuilder::new().create(db).await;
    let parent = MessageBuilder::new().thread(&thread).create(db).await;

    let thread = ThreadQuery::new()
        .forums(vec![thread.forum_id])
        .message_id(parent.message_id)
        .with_messages(true)
        .fetch_optional(db)
        .await
        .unwrap()
        .unwrap();

    (thread, parent)
}

async fn answer(thread: &Thread, parent: &Message, user: &User, mode: Autosubscribe, db: &PgPool) -> Answered {
    try_answer(thread, parent, user, mode, db).await.unwrap()
}

async fn try_answer(
    thread: &Thread,
    parent: &Message,
    user: &User,
    mode: Autosubscribe,
    db: &PgPool,
) -> Result<Answered, CoreError> {
    let input = NewMessage {
        subject: "Antwort".to_owned(),
        author: user.username.clone(),
        content: "Das ist eine Antwort.".to_owned(),
        user_id: Some(user.user_id),
        email: String::new(),
        homepage: String::new(),
        problematic_site: String::new(),
        tags: Vec::new(),
        uuid: None,
    };

    let settings = OptionsBuilder::new().min_tags_per_message(None).build();
    let opts = CreateOptions {
        create_tags: false,
        autosubscribe: mode,
        settings: &settings,
    };

    let (forum, _) = locate(parent, db).await;
    let target = MessageRef {
        forum: &forum,
        thread,
        message: parent,
    };

    let mut conn = db.acquire().await.unwrap();

    create::create_answer(target, &input, &ResolvedTags::default(), &[], opts, &mut conn).await
}

async fn subscriptions(db: &PgPool, user: &User) -> Vec<i64> {
    sqlx::query_scalar("SELECT message_id::bigint FROM subscriptions WHERE user_id = $1 ORDER BY message_id")
        .bind(user.user_id)
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_answer_stores_the_parent(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let user = UserBuilder::new().create(&db).await;

    let message_id = answer(&thread, &parent, &user, Autosubscribe::No, &db).await.message_id;

    let parent_id: Option<i64> = sqlx::query_scalar("SELECT parent_id FROM messages WHERE message_id = $1")
        .bind(message_id)
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!(Some(parent.message_id), parent_id);
    assert!(subscriptions(&db, &user).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_answer_rejects_parent_deleted_in_the_meantime(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let user = UserBuilder::new().create(&db).await;
    let moderator = UserBuilder::new().create(&db).await;

    let (forum, _) = locate(&parent, &db).await;
    let target = MessageRef {
        forum: &forum,
        thread: &thread,
        message: &parent,
    };

    let mut conn = db.acquire().await.unwrap();
    let _ = deletion::delete(target, None, false, moderator.user_id, &mut conn)
        .await
        .unwrap();

    let result = try_answer(&thread, &parent, &user, Autosubscribe::No, &db).await;

    assert!(matches!(result, Err(CoreError::Forbidden)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_answer_rejects_thread_archived_in_the_meantime(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let user = UserBuilder::new().create(&db).await;

    sqlx::query!("UPDATE threads SET archived = true WHERE thread_id = $1", thread.thread_id)
        .execute(&db)
        .await
        .unwrap();

    let result = try_answer(&thread, &parent, &user, Autosubscribe::No, &db).await;

    assert!(matches!(result, Err(CoreError::Forbidden)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn autosubscribe_modes_pick_their_target(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let own = UserBuilder::new().create(&db).await;
    let root = UserBuilder::new().create(&db).await;

    let message_id = answer(&thread, &parent, &own, Autosubscribe::Own, &db).await.message_id;
    answer(&thread, &parent, &root, Autosubscribe::Root, &db).await;

    assert_eq!(vec![message_id], subscriptions(&db, &own).await);
    assert_eq!(vec![thread.message_id], subscriptions(&db, &root).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn autosubscribe_is_skipped_when_an_ancestor_is_subscribed(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let user = UserBuilder::new().create(&db).await;
    SubscriptionBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    answer(&thread, &parent, &user, Autosubscribe::Yes, &db).await;

    assert_eq!(vec![thread.message_id], subscriptions(&db, &user).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_answer_rejects_invalid_input(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let input = NewMessage {
        author: "Hans Hase".to_owned(),
        content: "Das ist eine Antwort.".to_owned(),
        subject: String::new(),
        email: String::new(),
        homepage: String::new(),
        problematic_site: String::new(),
        tags: Vec::new(),
        user_id: None,
        uuid: None,
    };
    let settings = OptionsBuilder::new().min_tags_per_message(None).build();
    let opts = CreateOptions {
        create_tags: false,
        autosubscribe: Autosubscribe::No,
        settings: &settings,
    };

    let (forum, _) = locate(&parent, &db).await;
    let target = MessageRef {
        forum: &forum,
        thread: &thread,
        message: &parent,
    };

    let mut conn = db.acquire().await.unwrap();
    let result = create::create_answer(target, &input, &ResolvedTags::default(), &[], opts, &mut conn).await;

    assert!(matches!(result, Err(CoreError::Validation(_))));
}

async fn placement(message_id: i64, db: &PgPool) -> (i64, i64) {
    sqlx::query_as("SELECT thread_id, forum_id FROM messages WHERE message_id = $1")
        .bind(message_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn answers_follow_their_parent_into_a_split_thread(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let user = UserBuilder::new().create(&db).await;
    let (forum, _) = locate(&parent, &db).await;

    let mut conn = db.acquire().await.unwrap();
    let (new_thread, _) =
        moderation::split_thread(&thread, &parent, "Abgespalten", &forum, &forum, user.user_id, &mut conn)
            .await
            .unwrap();

    let answered = answer(&thread, &parent, &user, Autosubscribe::No, &db).await;

    assert_eq!((new_thread.thread_id, forum.forum_id), placement(answered.message_id, &db).await);
    assert_eq!(new_thread.thread_id, answered.thread.thread_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn answers_follow_their_parent_into_a_moved_thread(db: PgPool) {
    let (thread, parent) = thread_with_answer(&db).await;
    let user = UserBuilder::new().create(&db).await;
    let (from, _) = locate(&parent, &db).await;
    let to = ForumBuilder::new().create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let _ = moderation::move_thread(&thread, &from, &to, user.user_id, &mut conn)
        .await
        .unwrap();

    let answered = answer(&thread, &parent, &user, Autosubscribe::No, &db).await;

    assert_eq!((thread.thread_id, to.forum_id), placement(answered.message_id, &db).await);
    assert_eq!(to.forum_id, answered.forum.forum_id);
}
