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
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::messages::jobs::NotifyThreadMovedJob;
use cf_domains::settings::Notify;
use cf_domains::threads::Thread;
use cf_fixtures::{
    ForumBuilder, InterestingMessageBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder, SubscriptionBuilder,
    ThreadBuilder, UserBuilder,
};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn forum(pool: &PgPool, name: &str, permission: AccessLevel) -> Forum {
    ForumBuilder::new()
        .name(name)
        .slug(name.to_lowercase())
        .guest_access(permission)
        .user_access(permission)
        .create(pool)
        .await
}

async fn user(pool: &PgPool, username: &str, notify: Notify) -> User {
    let user = UserBuilder::new()
        .username(username)
        .email(format!("{username}@example.org"))
        .create(pool)
        .await;

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(OptionsBuilder::new().notify_on_move(Some(notify)).build())
        .create(pool)
        .await;

    user
}

async fn thread(pool: &PgPool, forum: &Forum, author: &User) -> Thread {
    let message = MessageBuilder::new()
        .user_id(author.user_id)
        .author(&author.username)
        .subject("Flexbox");

    ThreadBuilder::new().forum(forum).message(message).create(pool).await
}

async fn notify(pool: &PgPool, thread: &Thread, from: &Forum, actor: &User) -> cf_domains::AppState {
    let state = cf_fixtures::app_state(pool.clone()).await;

    NotifyThreadMovedJob {
        message_id: thread.message_id,
        from_forum_id: from.forum_id,
        actor_id: actor.user_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<NotifyThreadMovedJob>())
    .await
    .expect("notifications should be created");

    state
}

async fn notifications(pool: &PgPool) -> Vec<(i64, String, String)> {
    sqlx::query_as("SELECT recipient_id, otype, subject FROM notifications ORDER BY recipient_id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn notifies_participants_who_want_it(pool: PgPool) {
    let from = forum(&pool, "SELF", AccessLevel::Write).await;
    let to = forum(&pool, "HTML", AccessLevel::Write).await;
    let author = user(&pool, "author", Notify::Yes).await;
    let answerer = user(&pool, "answerer", Notify::No).await;
    let subscriber = user(&pool, "subscriber", Notify::Email).await;
    let interested = user(&pool, "interested", Notify::Yes).await;
    let moderator = user(&pool, "moderator", Notify::Yes).await;
    user(&pool, "bystander", Notify::Yes).await;

    let thread = thread(&pool, &to, &author).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .user_id(answerer.user_id)
        .create(&pool)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(moderator.user_id)
        .create(&pool)
        .await;
    SubscriptionBuilder::new()
        .user(&subscriber)
        .message(&answer)
        .create(&pool)
        .await;
    InterestingMessageBuilder::new()
        .user(&interested)
        .message_id(thread.message_id)
        .create(&pool)
        .await;

    notify(&pool, &thread, &from, &moderator).await;

    let subject = "Thread „Flexbox“ wurde von „SELF“ nach „HTML“ verschoben".to_owned();
    let mut expected = vec![
        (author.user_id, "thread:moved".to_owned(), subject.clone()),
        (subscriber.user_id, "thread:moved".to_owned(), subject.clone()),
        (interested.user_id, "thread:moved".to_owned(), subject),
    ];
    expected.sort();
    assert_eq!(expected, notifications(&pool).await);

    let mail_recipients: Vec<i64> =
        sqlx::query_scalar("SELECT (payload->>'user_id')::bigint FROM jobs WHERE job_name = 'NotificationMailerJob'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(vec![subscriber.user_id], mail_recipients);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn skips_users_without_read_access(pool: PgPool) {
    let from = forum(&pool, "SELF", AccessLevel::Write).await;
    let to = forum(&pool, "Intern", AccessLevel::None).await;
    let author = user(&pool, "author", Notify::Yes).await;
    let moderator = user(&pool, "moderator", Notify::Yes).await;
    let thread = thread(&pool, &to, &author).await;

    notify(&pool, &thread, &from, &moderator).await;

    assert!(notifications(&pool).await.is_empty());
}
