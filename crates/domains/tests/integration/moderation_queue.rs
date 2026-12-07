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
use cf_domains::badges::BadgeType;
use cf_domains::groups::AccessLevel;
use cf_domains::moderation_queue::{self, ReportInput};
use cf_fixtures::{
    BadgeBuilder, BadgeUserBuilder, ForumBuilder, MessageBuilder, ModerationQueueEntryBuilder, ThreadBuilder,
    UserBuilder,
};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

const MAX_LENGTH: usize = 12_288;

fn input(reason: &str, custom_reason: &str) -> ReportInput {
    ReportInput {
        reason: reason.to_owned(),
        custom_reason: custom_reason.to_owned(),
        duplicate_url: String::new(),
    }
}

async fn entry(message_id: i64, db: &PgPool) -> (i32, bool, String, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT reported, cleared, reason, custom_reason, resolution_action FROM moderation_queue WHERE message_id = \
         $1",
    )
    .bind(message_id)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn entries(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM moderation_queue")
        .fetch_one(db)
        .await
        .unwrap()
}

async fn clear(message_id: i64, db: &PgPool) {
    sqlx::query("UPDATE moderation_queue SET cleared = true, resolution_action = 'none' WHERE message_id = $1")
        .bind(message_id)
        .execute(db)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn same_reason_only_counts(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let first = moderation_queue::report(&message, &input("spam", ""), MAX_LENGTH, &mut conn)
        .await
        .unwrap();
    assert!(first.is_some());

    clear(message.message_id, &db).await;

    let second = moderation_queue::report(&message, &input("spam", ""), MAX_LENGTH, &mut conn)
        .await
        .unwrap();
    assert_eq!(second, None);
    assert_eq!(entry(message.message_id, &db).await, (2, true, "spam".to_owned(), None, Some("none".to_owned())));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn new_reason_reopens_cleared_entry(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let first = moderation_queue::report(&message, &input("spam", ""), MAX_LENGTH, &mut conn)
        .await
        .unwrap();
    clear(message.message_id, &db).await;

    let second = moderation_queue::report(&message, &input("custom", "Werbung"), MAX_LENGTH, &mut conn)
        .await
        .unwrap();
    assert_eq!(second.map(|e| e.moderation_queue_entry_id), first.map(|e| e.moderation_queue_entry_id));
    assert_eq!(entry(message.message_id, &db).await, (2, false, "custom".to_owned(), Some("Werbung".to_owned()), None));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn invalid_reports_are_rejected(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let result = moderation_queue::report(&message, &input("custom", ""), MAX_LENGTH, &mut conn).await;

    assert!(matches!(result, Err(CoreError::Validation(_))));
    assert_eq!(entries(&db).await, 0);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn too_long_custom_reasons_are_rejected(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();
    let reason = "a".repeat(MAX_LENGTH + 1);

    let result = moderation_queue::report(&message, &input("custom", &reason), MAX_LENGTH, &mut conn).await;

    assert!(matches!(result, Err(CoreError::Validation(_))));
    assert_eq!(entries(&db).await, 0);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_entries_filters_forums_and_open_state(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let open = MessageBuilder::new().thread(&thread).create(&db).await;
    let solved = MessageBuilder::new().thread(&thread).create(&db).await;
    let other_thread = ThreadBuilder::new().create(&db).await;
    let other = MessageBuilder::new().thread(&other_thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    moderation_queue::report(&open, &input("spam", ""), MAX_LENGTH, &mut conn)
        .await
        .unwrap();

    ModerationQueueEntryBuilder::new()
        .message(&solved)
        .cleared(true)
        .resolution_action("none")
        .create(&db)
        .await;

    moderation_queue::report(&other, &input("spam", ""), MAX_LENGTH, &mut conn)
        .await
        .unwrap();

    let message_ids = |page: moderation_queue::EntryPage| {
        page.entries
            .into_iter()
            .map(|e| e.message.message.message_id)
            .collect::<Vec<_>>()
    };

    let all = moderation_queue::list_entries(&[thread.forum_id], false, 1, 50, None, &mut conn)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(all.total, 2);
    assert_eq!(message_ids(all), vec![solved.message_id, open.message_id]);

    let only_open = moderation_queue::list_entries(&[thread.forum_id], true, 1, 50, None, &mut conn)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message_ids(only_open), vec![open.message_id]);

    let beyond = moderation_queue::list_entries(&[thread.forum_id], false, 2, 50, None, &mut conn)
        .await
        .unwrap();
    assert!(beyond.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn resolve_solves_only_once_and_audits(db: PgPool) {
    let thread = ThreadBuilder::new().create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let user = cf_fixtures::UserBuilder::new().create(&db).await;
    let session_user = cf_domains::accounts::get_session_user(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();
    let forum: cf_domains::forums::Forum = sqlx::query_as("SELECT * FROM forums WHERE forum_id = $1")
        .bind(thread.forum_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let mut conn = db.acquire().await.unwrap();

    let entry = moderation_queue::report(&message, &input("spam", ""), MAX_LENGTH, &mut conn)
        .await
        .unwrap()
        .unwrap();

    let resolution = moderation_queue::ResolveInput {
        resolution_action: "manual".to_owned(),
        resolution: "erledigt".to_owned(),
        ..Default::default()
    };
    let target = cf_domains::messages::MessageRef {
        forum: &forum,
        thread: &thread,
        message: &message,
    };

    let first = moderation_queue::resolve(&entry, &resolution, target, &session_user, MAX_LENGTH, &mut conn)
        .await
        .unwrap();
    assert!(first.is_some());

    let second = moderation_queue::resolve(&entry, &resolution, target, &session_user, MAX_LENGTH, &mut conn)
        .await
        .unwrap();
    assert!(second.is_none());

    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM auditing WHERE relation = 'moderation_queue' AND relid = $1 AND act = 'update'",
    )
    .bind(entry.moderation_queue_entry_id)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn resolve_rejects_closing_archived_threads(db: PgPool) {
    let thread = ThreadBuilder::new().archived(true).create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let user = cf_fixtures::UserBuilder::new().create(&db).await;
    let session_user = cf_domains::accounts::get_session_user(user.user_id, &db)
        .await
        .unwrap()
        .unwrap();
    let forum: cf_domains::forums::Forum = sqlx::query_as("SELECT * FROM forums WHERE forum_id = $1")
        .bind(thread.forum_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let mut conn = db.acquire().await.unwrap();

    let queued = moderation_queue::report(&message, &input("spam", ""), MAX_LENGTH, &mut conn)
        .await
        .unwrap()
        .unwrap();

    let resolution = moderation_queue::ResolveInput {
        resolution_action: "close".to_owned(),
        resolution: "erledigt".to_owned(),
        reason: "none".to_owned(),
        ..Default::default()
    };
    let target = cf_domains::messages::MessageRef {
        forum: &forum,
        thread: &thread,
        message: &message,
    };

    let result = moderation_queue::resolve(&queued, &resolution, target, &session_user, MAX_LENGTH, &mut conn).await;
    assert!(matches!(result, Err(CoreError::Validation(_))));
    assert!(!entry(message.message_id, &db).await.1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn badge_moderators_are_candidates_only_in_forums_with_write_access(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(&db)
        .await;
    BadgeUserBuilder::new().user(&user).badge(&badge).create(&db).await;

    let answer = ForumBuilder::new().user_access(AccessLevel::Answer).create(&db).await;
    let write = ForumBuilder::new().user_access(AccessLevel::Write).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    assert!(
        moderation_queue::moderator_candidates(&answer, &mut conn)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(vec![user.user_id], moderation_queue::moderator_candidates(&write, &mut conn).await.unwrap());
}
