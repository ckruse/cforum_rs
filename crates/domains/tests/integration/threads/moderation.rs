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
use cf_domains::effects::Effects;
use cf_domains::messages::create::NewMessage;
use cf_domains::messages::update::{Editor, UpdateOptions};
use cf_domains::messages::{self, Message, deletion};
use cf_domains::tags::ResolvedTags;
use cf_domains::threads::moderation::{self, SplitRequest};
use cf_fixtures::{ForumBuilder, MessageBuilder, OptionsBuilder, RedirectionBuilder, ThreadBuilder, UserBuilder};
use jiff::civil::date;
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::located;

async fn state(thread_id: i64, db: &PgPool) -> (bool, bool) {
    sqlx::query_as("SELECT sticky, COALESCE(flags->>'no-archive' = 'yes', false) FROM threads WHERE thread_id = $1")
        .bind(thread_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn audits(thread_id: i64, act: &str, db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'threads' AND relid = $1 AND act = $2")
        .bind(thread_id)
        .bind(act)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn stick_and_unstick_toggle_sticky_and_audit(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let changed = Effects::new().thread_changed(&forum, &thread, &[]);
    let mut conn = db.acquire().await.unwrap();

    let effects = moderation::stick(&forum, &thread, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, changed);
    assert_eq!(state(thread.thread_id, &db).await, (true, false));

    let effects = moderation::unstick(&forum, &thread, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, changed);
    assert_eq!(state(thread.thread_id, &db).await, (false, false));

    assert_eq!(audits(thread.thread_id, "sticky", &db).await, 1);
    assert_eq!(audits(thread.thread_id, "unsticky", &db).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forbid_and_allow_archive_toggle_flag_and_audit(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let changed = Effects::new().thread_changed(&forum, &thread, &[]);
    let mut conn = db.acquire().await.unwrap();

    let effects = moderation::forbid_archive(&forum, &thread, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, changed);
    assert_eq!(state(thread.thread_id, &db).await, (false, true));

    let effects = moderation::allow_archive(&forum, &thread, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, changed);
    assert_eq!(state(thread.thread_id, &db).await, (false, false));

    assert_eq!(audits(thread.thread_id, "no-archive-yes", &db).await, 1);
    assert_eq!(audits(thread.thread_id, "no-archive-no", &db).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn move_thread_moves_messages_and_writes_redirections(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let from = ForumBuilder::new().slug("self").create(&db).await;
    let to = ForumBuilder::new().slug("html").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&from)
        .slug("/2024/nov/24/umzug")
        .create(&db)
        .await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;

    RedirectionBuilder::new()
        .path("/html/2024/nov/24/umzug")
        .destination("/self")
        .create(&db)
        .await;

    let mut conn = db.acquire().await.unwrap();
    let effects = moderation::move_thread(&thread, &from, &to, moderator.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(
        effects,
        Effects::new()
            .thread_visibility_changed(&from, &thread, &[])
            .thread_visibility_changed(&to, &thread, &[])
            .unread_changed(from.forum_id)
            .unread_changed(to.forum_id)
    );

    let forum_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT forum_id FROM threads WHERE thread_id = $1 UNION ALL SELECT forum_id FROM messages WHERE thread_id = \
         $1",
    )
    .bind(thread.thread_id)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(forum_ids, vec![to.forum_id; 3]);

    let redirections: Vec<(String, String)> =
        sqlx::query_as("SELECT path, destination FROM redirections ORDER BY path")
            .fetch_all(&db)
            .await
            .unwrap();

    let mut expected = vec![("/self/2024/nov/24/umzug".to_owned(), "/html/2024/nov/24/umzug".to_owned())];
    for message_id in [thread.message_id, answer.message_id] {
        expected
            .push((format!("/self/2024/nov/24/umzug/{message_id}"), format!("/html/2024/nov/24/umzug/{message_id}")));
    }
    expected.sort();

    assert_eq!(redirections, expected);

    assert_eq!(audits(thread.thread_id, "move", &db).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn split_thread_moves_subtree_into_new_thread(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let from = ForumBuilder::new().slug("self").create(&db).await;
    let to = ForumBuilder::new().slug("html").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&from)
        .slug("/2024/nov/24/teilung")
        .create(&db)
        .await;
    let root: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(thread.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let split = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).parent(&split).create(&db).await;
    let sibling = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let (new_thread, effects) =
        moderation::split_thread(&thread, &split, "Neues Thema", &from, &to, moderator.user_id, &mut conn)
            .await
            .unwrap();

    assert_eq!(
        effects,
        Effects::new()
            .thread_visibility_changed(&from, &thread, &split.tags)
            .thread_visibility_changed(&to, &new_thread, &[])
            .unread_changed(from.forum_id)
            .unread_changed(to.forum_id)
    );

    let messages: Vec<(i64, i64, i64, Option<i64>)> =
        sqlx::query_as("SELECT message_id, thread_id, forum_id, parent_id FROM messages ORDER BY message_id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        messages,
        vec![
            (root.message_id, thread.thread_id, from.forum_id, None),
            (split.message_id, new_thread.thread_id, to.forum_id, None),
            (answer.message_id, new_thread.thread_id, to.forum_id, Some(split.message_id)),
            (sibling.message_id, thread.thread_id, from.forum_id, Some(root.message_id)),
        ]
    );
    assert_eq!(new_thread.message_id, split.message_id);

    let paths: Vec<(String, String)> = sqlx::query_as("SELECT path, destination FROM redirections ORDER BY path")
        .fetch_all(&db)
        .await
        .unwrap();
    let mut expected = [split.message_id, answer.message_id]
        .map(|id| (format!("/self/2024/nov/24/teilung/{id}"), format!("/html{}/{id}", new_thread.slug)))
        .to_vec();
    expected.sort();
    assert_eq!(paths, expected);

    assert_eq!(audits(new_thread.thread_id, "split", &db).await, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn split_thread_rejects_archived_threads(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().slug("self").create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;
    let root: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(thread.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let split = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let result =
        moderation::split_thread(&thread, &split, "Neues Thema", &forum, &forum, moderator.user_id, &mut conn).await;

    assert!(matches!(result, Err(CoreError::Forbidden)));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn split_thread_copies_ancestor_subscriptions(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let a = UserBuilder::new().create(&db).await;
    let b = UserBuilder::new().create(&db).await;
    let c = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let root: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(thread.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let middle = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;
    let split = MessageBuilder::new().thread(&thread).parent(&middle).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).parent(&split).create(&db).await;

    messages::subscribe(a.user_id, root.message_id, &db).await.unwrap();
    messages::subscribe(b.user_id, middle.message_id, &db).await.unwrap();
    messages::subscribe(c.user_id, answer.message_id, &db).await.unwrap();

    let mut conn = db.acquire().await.unwrap();
    let _ = moderation::split_thread(&thread, &split, "Neues Thema", &forum, &forum, moderator.user_id, &mut conn)
        .await
        .unwrap();

    let subscriptions: Vec<(i64, i64)> =
        sqlx::query_as("SELECT user_id, message_id FROM subscriptions ORDER BY user_id, message_id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        subscriptions,
        vec![
            (a.user_id, root.message_id),
            (a.user_id, split.message_id),
            (b.user_id, middle.message_id),
            (b.user_id, split.message_id),
            (c.user_id, answer.message_id),
        ]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn split_thread_of_deleted_subtree_creates_deleted_thread(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let root: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(thread.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let split = MessageBuilder::new().thread(&thread).parent(&root).create(&db).await;
    MessageBuilder::new().thread(&thread).parent(&split).create(&db).await;

    let target = located(&split, &db).await;
    let mut conn = db.acquire().await.unwrap();
    let _ = deletion::delete(target.target(), None, false, moderator.user_id, &mut conn)
        .await
        .unwrap();
    let (new_thread, _) =
        moderation::split_thread(&thread, &split, "Neues Thema", &forum, &forum, moderator.user_id, &mut conn)
            .await
            .unwrap();

    let deleted: Vec<(i64, bool)> = sqlx::query_as("SELECT thread_id, deleted FROM threads ORDER BY thread_id")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(deleted, vec![(thread.thread_id, false), (new_thread.thread_id, true)]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn split_thread_recomputes_latest_message_of_both_threads(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .created_at(date(2020, 1, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let root: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(thread.message_id)
        .fetch_one(&db)
        .await
        .unwrap();
    let split = MessageBuilder::new()
        .thread(&thread)
        .parent(&root)
        .created_at(date(2020, 1, 2).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&thread)
        .parent(&split)
        .created_at(date(2020, 1, 3).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let sibling = MessageBuilder::new()
        .thread(&thread)
        .parent(&root)
        .created_at(date(2020, 1, 2).at(18, 0, 0, 0))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .parent(&root)
        .deleted(true)
        .created_at(date(2020, 1, 5).at(12, 0, 0, 0))
        .create(&db)
        .await;

    let mut conn = db.acquire().await.unwrap();
    let (new_thread, _) =
        moderation::split_thread(&thread, &split, "Neues Thema", &forum, &forum, moderator.user_id, &mut conn)
            .await
            .unwrap();

    let latest: Vec<(i64, DateTime)> =
        sqlx::query_as("SELECT thread_id, latest_message FROM threads ORDER BY thread_id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        latest,
        vec![
            (thread.thread_id, sibling.created_at),
            (new_thread.thread_id, answer.created_at)
        ]
    );
}

fn split_input(message: &Message, subject: &str) -> NewMessage {
    NewMessage {
        subject: subject.to_owned(),
        author: message.author.clone(),
        content: "Neuer Inhalt für den abgespaltenen Thread.".to_owned(),
        user_id: message.user_id,
        email: String::new(),
        homepage: String::new(),
        problematic_site: String::new(),
        tags: Vec::new(),
        uuid: None,
    }
}

async fn split_with(
    message: &Message,
    subject: &str,
    moderator: i64,
    db: &PgPool,
) -> Result<(cf_domains::threads::Thread, Effects), CoreError> {
    let target = located(message, db).await;
    let input = split_input(message, subject);
    let settings = OptionsBuilder::new().min_tags_per_message(None).build();
    let editor = Editor {
        user_id: Some(moderator),
        name: message.author.clone(),
        change_author: true,
    };
    let request = SplitRequest {
        input: &input,
        tags: &ResolvedTags::default(),
        mentions: &[],
        editor: &editor,
        opts: UpdateOptions {
            create_tags: false,
            delete_versions: false,
            settings: &settings,
        },
        to: &target.forum,
        user_id: moderator,
    };

    let mut conn = db.acquire().await.unwrap();
    moderation::split_message(target.target(), request, &mut conn).await
}

async fn subject_and_thread(message_id: i64, db: &PgPool) -> (String, i64) {
    sqlx::query_as("SELECT subject, thread_id FROM messages WHERE message_id = $1")
        .bind(message_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn split_message_updates_and_splits_together(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;

    let (new_thread, _) = split_with(&answer, "Neues Thema", moderator.user_id, &db)
        .await
        .unwrap();

    assert_ne!(thread.thread_id, new_thread.thread_id);
    assert_eq!(("Neues Thema".to_owned(), new_thread.thread_id), subject_and_thread(answer.message_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn split_message_leaves_everything_alone_on_invalid_input(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;

    let result = split_with(&answer, "", moderator.user_id, &db).await;
    let threads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM threads")
        .fetch_one(&db)
        .await
        .unwrap();

    assert!(matches!(result, Err(CoreError::Validation(_))), "unexpected result {result:?}");
    assert_eq!(1, threads);
    assert_eq!((answer.subject.clone(), thread.thread_id), subject_and_thread(answer.message_id, &db).await);
}
