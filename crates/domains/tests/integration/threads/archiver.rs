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

use cf_domains::forums::Forum;
use cf_domains::live::LiveEvent;
use cf_domains::messages::{Message, deletion};
use cf_domains::notifications::ObjectType;
use cf_domains::page_cache::{CacheKey, CachePolicy, Site};
use cf_domains::search::IndexMessageJob;
use cf_domains::settings::Options;
use cf_domains::threads::{ArchiverJob, Flags};
use cf_fixtures::{
    ForumBuilder, MessageBuilder, MessageTagBuilder, NotificationBuilder, OptionsBuilder, ReadMessageBuilder,
    SettingsBuilder, TagBuilder, ThreadBuilder, UserBuilder,
};
use cf_jobs::{Job, WorkerJob};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::{located, queued_message_ids};

fn days_ago(days: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(days * 24))
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .into()
}

async fn forum_with(options: Options, db: &PgPool) -> Forum {
    let forum = ForumBuilder::new().create(db).await;
    SettingsBuilder::new()
        .forum_id(forum.forum_id)
        .options(options)
        .create(db)
        .await;
    forum
}

async fn run(db: &PgPool) {
    ArchiverJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<ArchiverJob>())
        .await
        .expect("job should succeed");
}

async fn archived_ids(db: &PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT thread_id FROM threads WHERE archived ORDER BY thread_id")
        .fetch_all(db)
        .await
        .unwrap()
}

async fn audit_acts(db: &PgPool) -> Vec<(i64, String)> {
    sqlx::query_as("SELECT relid, act FROM auditing WHERE relation = 'threads' ORDER BY relid")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archives_oldest_threads_above_max_threads(db: PgPool) {
    let options = OptionsBuilder::new().max_threads(Some(2)).build();
    let forum = forum_with(options, &db).await;
    let user = UserBuilder::new().create(&db).await;

    ThreadBuilder::new()
        .forum(&forum)
        .sticky(true)
        .created_at(days_ago(10))
        .create(&db)
        .await;
    let oldest = ThreadBuilder::new()
        .forum(&forum)
        .created_at(days_ago(5))
        .message(MessageBuilder::new().ip("192.168.1.1"))
        .create(&db)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(days_ago(1))
        .create(&db)
        .await;

    ReadMessageBuilder::new()
        .user(&user)
        .message_id(oldest.message_id)
        .create(&db)
        .await;

    run(&db).await;

    assert_eq!(vec![oldest.thread_id], archived_ids(&db).await);
    assert_eq!(vec![(oldest.thread_id, "archive".to_owned())], audit_acts(&db).await);

    let ip: Option<String> = sqlx::query_scalar("SELECT ip FROM messages WHERE message_id = $1")
        .bind(oldest.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(None, ip);

    let read: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM read_messages WHERE message_id = $1")
        .bind(oldest.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(0, read);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deletes_expired_no_archive_threads(db: PgPool) {
    let options = OptionsBuilder::new().max_age_no_archive(Some(7)).build();
    let forum = forum_with(options, &db).await;

    let expired = ThreadBuilder::new()
        .forum(&forum)
        .flags(Flags { no_archive: true })
        .created_at(days_ago(8))
        .create(&db)
        .await;
    let fresh = ThreadBuilder::new()
        .forum(&forum)
        .flags(Flags { no_archive: true })
        .created_at(days_ago(1))
        .create(&db)
        .await;
    let recipient = UserBuilder::new().create(&db).await;
    NotificationBuilder::new()
        .recipient(&recipient)
        .oid(expired.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&db)
        .await;

    run(&db).await;

    let notifications: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(0, notifications);

    let remaining: Vec<i64> = sqlx::query_scalar("SELECT thread_id FROM threads ORDER BY thread_id")
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(vec![fresh.thread_id], remaining);
    assert_eq!(vec![(expired.thread_id, "autodestroy".to_owned())], audit_acts(&db).await);
    assert_eq!(vec![expired.message_id], queued_message_ids(IndexMessageJob::NAME, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_no_archive_thread_invalidates_tag_pages(db: PgPool) {
    let options = OptionsBuilder::new().max_age_no_archive(Some(7)).build();
    let forum = forum_with(options, &db).await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .flags(Flags { no_archive: true })
        .created_at(days_ago(10))
        .create(&db)
        .await;
    let css = TagBuilder::new().slug("css").create(&db).await;
    MessageTagBuilder::new()
        .message_id(thread.message_id)
        .tag(&css)
        .create(&db)
        .await;

    let state = cf_fixtures::app_state(db.clone()).await;
    let affected = ["/tags/css", "/tags/css/feed.atom"];
    let unaffected = ["/tags/html"];

    for path in affected.iter().chain(&unaffected) {
        let key = CacheKey::new(Site::Forum, path, "_").unwrap();
        state
            .page_cache
            .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), state.page_cache.generation())
            .await;
    }

    ArchiverJob
        .execute(state.clone(), &cf_fixtures::job_model::<ArchiverJob>())
        .await
        .expect("job should succeed");

    for path in affected {
        let key = CacheKey::new(Site::Forum, path, "_").unwrap();
        assert!(state.page_cache.get(&key).await.is_none(), "{path} should be invalidated");
    }

    for path in unaffected {
        let key = CacheKey::new(Site::Forum, path, "_").unwrap();
        assert!(state.page_cache.get(&key).await.is_some(), "{path} should stay cached");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn inactive_archiver_leaves_threads_alone(db: PgPool) {
    let options = OptionsBuilder::new()
        .archiver_active(Some(false))
        .max_threads(Some(0))
        .build();
    let forum = forum_with(options, &db).await;
    ThreadBuilder::new().forum(&forum).create(&db).await;

    run(&db).await;

    assert_eq!(Vec::<i64>::new(), archived_ids(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archives_expired_deleted_threads(db: PgPool) {
    let options = OptionsBuilder::new().max_age_deleted(Some(7)).build();
    let forum = forum_with(options, &db).await;
    let moderator = UserBuilder::new().create(&db).await;

    let expired = ThreadBuilder::new()
        .forum(&forum)
        .created_at(days_ago(8))
        .create(&db)
        .await;
    let fresh = ThreadBuilder::new()
        .forum(&forum)
        .created_at(days_ago(1))
        .create(&db)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(days_ago(8))
        .create(&db)
        .await;

    let mut conn = db.acquire().await.unwrap();
    for thread in [&expired, &fresh] {
        let root: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
            .bind(thread.message_id)
            .fetch_one(&db)
            .await
            .unwrap();
        let target = located(&root, &db).await;
        let _ = deletion::delete(target.target(), None, false, moderator.user_id, &mut conn)
            .await
            .unwrap();
    }
    drop(conn);

    run(&db).await;

    assert_eq!(vec![expired.thread_id], archived_ids(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn applies_effects_once_per_forum(db: PgPool) {
    let options = OptionsBuilder::new().max_threads(Some(1)).build();
    let forum = forum_with(options, &db).await;

    for days in 1..=4 {
        ThreadBuilder::new()
            .forum(&forum)
            .created_at(days_ago(days))
            .create(&db)
            .await;
    }

    let state = cf_fixtures::app_state(db.clone()).await;
    let mut events = state.live.subscribe();

    ArchiverJob
        .execute(state, &cf_fixtures::job_model::<ArchiverJob>())
        .await
        .expect("job should succeed");

    let events = std::iter::from_fn(|| events.try_recv().ok()).collect::<Vec<_>>();
    let unread = events
        .iter()
        .filter(|event| matches!(***event, LiveEvent::UnreadChanged { forum_id } if forum_id == forum.forum_id))
        .count();
    let changed = events
        .iter()
        .filter(|event| matches!(***event, LiveEvent::ThreadChanged { .. }))
        .count();

    assert_eq!(3, archived_ids(&db).await.len());
    assert_eq!(1, unread);
    assert_eq!(3, changed);
}
