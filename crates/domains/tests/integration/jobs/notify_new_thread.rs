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
use cf_domains::groups::PermissionType;
use cf_domains::messages::Flags;
use cf_domains::messages::jobs::{NotificationMailerJob, NotifyNewThreadJob};
use cf_domains::settings::{Notify, Options};
use cf_domains::threads::Thread;
use cf_fixtures::{ForumBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn forum(pool: &PgPool, permission: PermissionType) -> Forum {
    ForumBuilder::new().standard_permission(permission).create(pool).await
}

async fn user(pool: &PgPool, username: &str, options: Options) -> User {
    let user = UserBuilder::new()
        .username(username)
        .email(format!("{username}@example.org"))
        .create(pool)
        .await;

    SettingsBuilder::new()
        .user_id(user.user_id)
        .options(options)
        .create(pool)
        .await;

    user
}

fn watching(notify: Notify) -> Options {
    OptionsBuilder::new().notify_on_new_thread(Some(notify)).build()
}

async fn thread(pool: &PgPool, forum: &Forum, author: &User, mentioned: &[&User]) -> Thread {
    let flags = Flags {
        mentions: mentioned
            .iter()
            .map(|user| (user.username.clone(), user.user_id, false))
            .collect(),
        no_answer_admin: None,
        no_answer: false,
        accepted: false,
        flagged: None,
        flagged_dup_url: None,
        reason: None,
        custom_reason: None,
    };

    let message = MessageBuilder::new()
        .user_id(author.user_id)
        .author(&author.username)
        .subject("Flexbox")
        .flags(flags);

    ThreadBuilder::new().forum(forum).message(message).create(pool).await
}

async fn notify(pool: &PgPool, thread: &Thread) -> cf_domains::AppState {
    let state = cf_fixtures::app_state(pool.clone()).await;

    NotifyNewThreadJob {
        message_id: thread.message_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<NotifyNewThreadJob>())
    .await
    .expect("notifications should be created");

    state
}

async fn notifications(pool: &PgPool) -> Vec<(i64, String)> {
    sqlx::query_as("SELECT recipient_id, otype FROM notifications ORDER BY recipient_id, otype")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn notifies_mentioned_users_and_watchers_once(pool: PgPool) {
    let forum = forum(&pool, PermissionType::Write).await;
    let author = user(&pool, "author", watching(Notify::Yes)).await;
    let mentioned = user(&pool, "mentioned", Options::default()).await;
    let watcher = user(&pool, "watcher", watching(Notify::Yes)).await;
    let both = user(&pool, "both", watching(Notify::Yes)).await;
    let thread = thread(&pool, &forum, &author, &[&mentioned, &both, &author]).await;

    notify(&pool, &thread).await;

    let mut expected = vec![
        (mentioned.user_id, "message:mention".to_owned()),
        (watcher.user_id, "message:create-answer".to_owned()),
        (both.user_id, "message:mention".to_owned()),
    ];
    expected.sort();

    assert_eq!(expected, notifications(&pool).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn skips_users_without_read_access(pool: PgPool) {
    let forum = forum(&pool, PermissionType::Private).await;
    let author = user(&pool, "author", Options::default()).await;
    let mentioned = user(&pool, "mentioned", Options::default()).await;
    user(&pool, "watcher", watching(Notify::Yes)).await;
    let thread = thread(&pool, &forum, &author, &[&mentioned]).await;

    notify(&pool, &thread).await;

    assert!(notifications(&pool).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn sends_mails_to_users_who_want_them(pool: PgPool) {
    let forum = forum(&pool, PermissionType::Write).await;
    let author = user(&pool, "author", Options::default()).await;
    let watcher = user(&pool, "watcher", watching(Notify::Email)).await;
    let thread = thread(&pool, &forum, &author, &[]).await;

    let state = notify(&pool, &thread).await;

    let payload: serde_json::Value =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = 'NotificationMailerJob'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let job: NotificationMailerJob = serde_json::from_value(payload).unwrap();

    assert_eq!(watcher.user_id, job.user_id);

    job.execute(state.clone(), &cf_fixtures::job_model::<NotificationMailerJob>())
        .await
        .expect("mail should be sent");

    let sent = state.outbox.sent();
    assert_eq!(1, sent.len());
    assert_eq!("watcher@example.org", sent[0].to_email);
    assert_eq!("neue Benachrichtigung: „neuer Thread von author: „Flexbox““", sent[0].subject);

    let url = cf_domains::paths::message_url(&state.config, Some(&forum), &thread, thread.message_id);
    assert!(sent[0].text.contains(&url), "{}", sent[0].text);
    assert!(sent[0].html.contains(&url), "{}", sent[0].html);
}
