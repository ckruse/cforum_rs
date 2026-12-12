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
use cf_domains::groups::AccessLevel;
use cf_domains::search::IndexMessageJob;
use cf_domains::tags::{self, TagCursor, TaggedMessages, synonyms};
use cf_domains::visibility::Visibility;
use cf_fixtures::{ForumBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder};
use cf_jobs::Job;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use crate::support::queued_message_ids;

async fn tag_links(db: &PgPool, tag_id: i64) -> Vec<i64> {
    sqlx::query_scalar("SELECT message_id FROM messages_tags WHERE tag_id = $1 ORDER BY message_id")
        .bind(tag_id)
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn merge_refuses_to_merge_a_tag_into_itself(db: PgPool) {
    let html = TagBuilder::new().tag_name("html").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let result = tags::merge(&html, &html, None, &mut conn).await;

    assert!(matches!(result, Err(CoreError::Validation(_))));
    assert!(tags::get_tag_by_id(html.tag_id, &db).await.unwrap().is_some());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn merge_moves_messages_and_synonyms(db: PgPool) {
    let html = TagBuilder::new().tag_name("html").create(&db).await;
    let html5 = TagBuilder::new().tag_name("html5").create(&db).await;
    let _ = synonyms::create_synonym(&html5, "h5", None, &db).await.unwrap();

    let both = ThreadBuilder::new().create(&db).await;
    let only_old = ThreadBuilder::new().create(&db).await;

    for (tag, message_id) in [
        (&html, both.message_id),
        (&html5, both.message_id),
        (&html5, only_old.message_id),
    ] {
        MessageTagBuilder::new()
            .tag(tag)
            .message_id(message_id)
            .create(&db)
            .await;
    }

    let mut conn = db.acquire().await.unwrap();
    let effects = tags::merge(&html5, &html, None, &mut conn).await.unwrap();

    let mut expected_ids = vec![both.message_id, only_old.message_id];
    expected_ids.sort_unstable();
    let mut message_ids = queued_message_ids(IndexMessageJob::NAME, &db).await;
    message_ids.sort_unstable();

    assert_eq!(effects, Effects::new().all_pages());
    assert_eq!(expected_ids, message_ids);
    assert_eq!(expected_ids, tag_links(&db, html.tag_id).await);
    assert_eq!(None, tags::get_tag_by_id(html5.tag_id, &db).await.unwrap());

    let merged = tags::get_tag_by_id(html.tag_id, &db).await.unwrap().unwrap();
    assert_eq!(2, merged.num_messages);

    let names = synonyms::list_synonyms(html.tag_id, &db)
        .await
        .unwrap()
        .into_iter()
        .map(|synonym| synonym.synonym)
        .collect::<Vec<_>>();
    assert_eq!(vec!["h5".to_owned(), "html5".to_owned()], names);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn tag_listing_respects_visibility(db: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(&db)
        .await;
    let hidden_forum = ForumBuilder::new().create(&db).await;

    let css = TagBuilder::new().tag_name("css").create(&db).await;
    let flexbox = TagBuilder::new().tag_name("flexbox").create(&db).await;

    let visible = ThreadBuilder::new().forum(&forum).create(&db).await;
    let deleted = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().deleted(true))
        .create(&db)
        .await;
    let elsewhere = ThreadBuilder::new().forum(&hidden_forum).create(&db).await;

    for thread in [&visible, &deleted, &elsewhere] {
        MessageTagBuilder::new()
            .tag(&css)
            .message_id(thread.message_id)
            .create(&db)
            .await;
        MessageTagBuilder::new()
            .tag(&flexbox)
            .message_id(thread.message_id)
            .create(&db)
            .await;
    }

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        ..Visibility::new()
    };

    let mut conn = db.acquire().await.unwrap();
    let css = tags::get_tag_by_id(css.tag_id, &mut *conn).await.unwrap().unwrap();
    let page = tags::messages_for_tag(&css, &vis, TagCursor::Latest, 10, &mut conn)
        .await
        .unwrap();

    assert_eq!(vec![visible.message_id], message_ids(&page));
    assert_eq!((None, None), (page.older, page.newer));

    let related = tags::related_tags(css.tag_id, &vis, 10, &mut conn).await.unwrap();
    let related = related
        .into_iter()
        .map(|related| (related.tag.tag_name, related.shared))
        .collect::<Vec<_>>();
    assert_eq!(vec![("flexbox".to_owned(), 1)], related);
}

fn message_ids(page: &TaggedMessages) -> Vec<i64> {
    page.messages.iter().map(|tagged| tagged.message.message_id).collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn messages_for_tag_pages_by_message_id(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let css = TagBuilder::new().tag_name("css").create(&db).await;
    let mut ids = Vec::new();

    for _ in 0..3 {
        let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
        MessageTagBuilder::new()
            .tag(&css)
            .message_id(thread.message_id)
            .create(&db)
            .await;
        ids.push(thread.message_id);
    }

    let [oldest, middle, newest] = ids.as_slice() else {
        unreachable!();
    };

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        ..Visibility::new()
    };
    let mut conn = db.acquire().await.unwrap();

    let latest = tags::messages_for_tag(&css, &vis, TagCursor::Latest, 2, &mut conn)
        .await
        .unwrap();
    assert_eq!(vec![*newest, *middle], message_ids(&latest));
    assert_eq!((Some(*middle), None), (latest.older, latest.newer));

    let older = tags::messages_for_tag(&css, &vis, TagCursor::Before(*middle), 2, &mut conn)
        .await
        .unwrap();
    assert_eq!(vec![*oldest], message_ids(&older));
    assert_eq!((None, Some(*oldest)), (older.older, older.newer));

    let newer = tags::messages_for_tag(&css, &vis, TagCursor::After(*oldest), 2, &mut conn)
        .await
        .unwrap();
    assert_eq!(vec![*newest, *middle], message_ids(&newer));
    assert_eq!((Some(*middle), None), (newer.older, newer.newer));
}

async fn num_messages(db: &PgPool, tag_id: i64) -> i64 {
    tags::get_tag_by_id(tag_id, db).await.unwrap().unwrap().num_messages
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn num_messages_counts_only_visible_messages(db: PgPool) {
    let css = TagBuilder::new().tag_name("css").create(&db).await;
    let visible = ThreadBuilder::new().create(&db).await;
    let draft = ThreadBuilder::new()
        .message(MessageBuilder::new().draft(true))
        .create(&db)
        .await;

    for thread in [&visible, &draft] {
        MessageTagBuilder::new()
            .tag(&css)
            .message_id(thread.message_id)
            .create(&db)
            .await;
    }

    assert_eq!(1, num_messages(&db, css.tag_id).await);

    sqlx::query("UPDATE messages SET deleted = true WHERE message_id = $1")
        .bind(visible.message_id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(0, num_messages(&db, css.tag_id).await);

    sqlx::query("UPDATE messages SET deleted = false WHERE message_id = $1")
        .bind(visible.message_id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(1, num_messages(&db, css.tag_id).await);

    sqlx::query("DELETE FROM threads WHERE thread_id = $1")
        .bind(visible.thread_id)
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(0, num_messages(&db, css.tag_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_audits_only_new_tags(db: PgPool) {
    let mut conn = db.acquire().await.unwrap();
    let created = tags::create("Rust", "rust", None, &mut conn).await.unwrap();
    let existing = tags::create("rust", "rust", None, &mut conn).await.unwrap();

    let audits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'tags' AND relid = $1")
        .bind(created.tag_id)
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!(created.tag_id, existing.tag_id);
    assert_eq!(1, audits);
}
