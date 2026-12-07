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

use cf_domains::effects::Effects;
use cf_domains::messages::{Flags, Message, deletion};
use cf_domains::notifications::ObjectType;
use cf_domains::search::IndexMessageJob;
use cf_fixtures::{MessageBuilder, NotificationBuilder, ScoreBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::Job;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::{located, queued_message_ids};

async fn states(message_ids: &[i64], db: &PgPool) -> Vec<(i64, bool, Option<String>)> {
    sqlx::query_as(
        "SELECT message_id, deleted, flags->>'reason' FROM messages WHERE message_id = ANY($1) ORDER BY message_id",
    )
    .bind(message_ids)
    .fetch_all(db)
    .await
    .unwrap()
}

async fn audits(message_id: i64, act: &str, db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'messages' AND relid = $1 AND act = $2")
        .bind(message_id)
        .bind(act)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_marks_subtree_and_keeps_reason_on_root_only(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let recipient = UserBuilder::new().create(&db).await;
    let author = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let root = MessageBuilder::new().thread(&thread).create(&db).await;
    let deleted = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .parent(&deleted)
        .user_id(author.user_id)
        .flags(Flags {
            accepted: true,
            ..Flags::default()
        })
        .create(&db)
        .await;
    ScoreBuilder::new()
        .user(&author)
        .message(&answer)
        .value(15)
        .create(&db)
        .await;
    NotificationBuilder::new()
        .recipient(&recipient)
        .oid(answer.message_id)
        .otype(ObjectType::MessageAnswer)
        .create(&db)
        .await;

    let target = located(&deleted, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let effects = deletion::delete(target.target(), Some("spam"), false, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(
        effects,
        Effects::new()
            .thread_visibility_changed(&target.forum, &target.thread, &[])
            .unread_changed(target.forum.forum_id)
            .counts_changed(recipient.user_id)
            .user_changed(author.user_id)
            .counts_changed(author.user_id)
    );

    assert!(!load(answer.message_id, &db).await.flags.accepted);

    let scores: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM scores WHERE message_id = $1")
        .bind(answer.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(scores, 0);

    assert_eq!(queued_message_ids(IndexMessageJob::NAME, &db).await, vec![deleted.message_id, answer.message_id]);

    assert_eq!(
        states(&[root.message_id, deleted.message_id, answer.message_id], &db).await,
        vec![
            (root.message_id, false, None),
            (deleted.message_id, true, Some("spam".to_owned())),
            (answer.message_id, true, None),
        ]
    );

    let notifications: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE recipient_id = $1")
        .bind(recipient.user_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(notifications, 0);
    assert_eq!(audits(deleted.message_id, "destroy", &db).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn restore_undeletes_subtree_and_drops_reason(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let root = MessageBuilder::new().thread(&thread).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;

    let target = located(&root, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let _ = deletion::delete(target.target(), Some("spam"), false, moderator.user_id, &mut conn)
        .await
        .unwrap();

    let effects = deletion::restore(target.target(), moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(
        effects,
        Effects::new()
            .thread_visibility_changed(&target.forum, &target.thread, &[])
            .unread_changed(target.forum.forum_id)
    );

    assert_eq!(
        queued_message_ids(IndexMessageJob::NAME, &db).await,
        vec![root.message_id, answer.message_id, root.message_id, answer.message_id]
    );

    assert_eq!(
        states(&[root.message_id, answer.message_id], &db).await,
        vec![(root.message_id, false, None), (answer.message_id, false, None)]
    );
    assert_eq!(audits(root.message_id, "restore", &db).await, 1);
}

async fn thread_deleted(thread_id: i64, db: &PgPool) -> bool {
    sqlx::query_scalar("SELECT deleted FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn load(message_id: i64, db: &PgPool) -> Message {
    sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(message_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_and_restoring_the_root_syncs_the_thread(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let root = load(thread.message_id, &db).await;
    MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;
    assert!(!thread_deleted(thread.thread_id, &db).await);

    let target = located(&root, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let _ = deletion::delete(target.target(), None, false, moderator.user_id, &mut conn)
        .await
        .unwrap();
    assert!(thread_deleted(thread.thread_id, &db).await);

    let _ = deletion::restore(target.target(), moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert!(!thread_deleted(thread.thread_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deleting_an_answer_keeps_the_thread(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let root = load(thread.message_id, &db).await;
    let answer = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;

    let target = located(&answer, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let _ = deletion::delete(target.target(), None, false, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert!(!thread_deleted(thread.thread_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_can_forbid_archiving_for_root_only(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let answer_target = located(&answer, &db).await;
    let _ = deletion::delete(answer_target.target(), None, true, moderator.user_id, &mut conn)
        .await
        .unwrap();

    let thread_audits = |db: PgPool| async move {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM auditing WHERE relation = 'threads' AND relid = $1 AND act = 'no-archive-yes'",
        )
        .bind(thread.thread_id)
        .fetch_one(&db)
        .await
        .unwrap()
    };

    assert_eq!(thread_audits(db.clone()).await, 0);

    let root: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(thread.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let root_target = located(&root, &db).await;
    let _ = deletion::delete(root_target.target(), None, true, moderator.user_id, &mut conn)
        .await
        .unwrap();

    let flag: Option<String> = sqlx::query_scalar("SELECT flags->>'no-archive' FROM threads WHERE thread_id = $1")
        .bind(thread.thread_id)
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!(flag, Some("yes".to_owned()));
    assert_eq!(thread_audits(db.clone()).await, 1);
}
