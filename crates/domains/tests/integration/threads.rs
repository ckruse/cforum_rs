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

mod archiver;
mod create;
mod latest_message;
mod moderation;

use cf_domains::messages::Flags;
use cf_domains::settings::{OpenClose, SortThreads};
use cf_domains::threads::{self, Thread, ThreadQuery};
use cf_domains::visibility::{Deleted, Visibility};
use cf_fixtures::{
    ForumBuilder, InvisibleThreadBuilder, MessageBuilder, MessageTagBuilder, OpenedClosedThreadBuilder,
    ReadMessageBuilder, TagBuilder, ThreadBuilder, UserBuilder,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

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

fn thread_ids(threads: &[Thread]) -> Vec<i64> {
    threads.iter().map(|t| t.thread_id).collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn latest_per_forum_limits_threads_per_forum(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let other_forum = ForumBuilder::new().create(&db).await;

    ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;
    let newest = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let older = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(3))
        .create(&db)
        .await;
    ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(5))
        .create(&db)
        .await;
    let other = ThreadBuilder::new()
        .forum(&other_forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id, other_forum.forum_id], None);
    let threads = ThreadQuery::new()
        .visibility(vis)
        .include_archived(false)
        .fetch_latest_per_forum(2, &db)
        .await
        .unwrap();

    assert_eq!(vec![newest.thread_id, other.thread_id, older.thread_id], thread_ids(&threads));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn latest_per_forum_respects_user_thread_states(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let closed = ThreadBuilder::new().forum(&forum).create(&db).await;
    let invisible = ThreadBuilder::new().forum(&forum).create(&db).await;

    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&closed)
        .state(OpenClose::Closed)
        .create(&db)
        .await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&invisible)
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], Some(user.user_id));
    let threads = ThreadQuery::new()
        .visibility(vis)
        .include_archived(false)
        .fetch_latest_per_forum(10, &db)
        .await
        .unwrap();

    assert_eq!(vec![closed.thread_id], thread_ids(&threads));
    assert_eq!(Some(OpenClose::Closed), threads[0].open_state);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unanswered_returns_threads_without_visible_answers(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;

    let unanswered = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(1))
        .create(&db)
        .await;

    let answered = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    MessageBuilder::new().thread(&answered).create(&db).await;

    let deleted_answer = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(3))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&deleted_answer)
        .deleted(true)
        .create(&db)
        .await;

    ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().flags(Flags {
            no_answer: true,
            mentions: vec![],
            no_answer_admin: None,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            reason: None,
            custom_reason: None,
        }))
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], None);
    let threads = ThreadQuery::new()
        .visibility(vis)
        .include_archived(false)
        .unanswered(true)
        .sticky_first(true)
        .order(SortThreads::Descending)
        .limit(10)
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(vec![unanswered.thread_id, deleted_answer.thread_id], thread_ids(&threads));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_by_tid_includes_archived_threads(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let current = ThreadBuilder::new()
        .forum(&forum)
        .tid(4711)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let archived = ThreadBuilder::new()
        .forum(&forum)
        .tid(4711)
        .archived(true)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    ThreadBuilder::new().forum(&forum).tid(4712).create(&db).await;

    let vis = visibility(vec![forum.forum_id], None);
    let threads = ThreadQuery::new()
        .visibility(vis)
        .tid(4711)
        .order(SortThreads::Descending)
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(vec![current.thread_id, archived.thread_id], thread_ids(&threads));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn find_by_message_id_finds_thread_of_visible_message(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;
    let deleted = MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;

    let vis = visibility(vec![forum.forum_id], None);

    let found = ThreadQuery::new()
        .visibility(vis.clone())
        .message_id(answer.message_id)
        .fetch_optional(&db)
        .await
        .unwrap();
    assert_eq!(Some(thread.thread_id), found.map(|t| t.thread_id));

    let found = ThreadQuery::new()
        .visibility(vis.clone())
        .message_id(deleted.message_id)
        .fetch_optional(&db)
        .await
        .unwrap();
    assert!(found.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn load_messages_assigns_messages_and_authors_to_threads(db: PgPool) {
    let user = UserBuilder::new().username("alice").create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let first = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    let answer = MessageBuilder::new()
        .thread(&first)
        .user_id(user.user_id)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    let second = ThreadBuilder::new().forum(&forum).create(&db).await;

    let vis = visibility(vec![forum.forum_id], None);
    let mut threads = vec![first.clone(), second.clone()];
    let mut conn = db.acquire().await.unwrap();
    threads::load_messages(&mut threads, &vis, &mut conn).await.unwrap();

    assert_eq!(Some(first.message_id), threads[0].root().map(|m| m.message_id));
    assert_eq!(1, threads[0].answer_count());

    let loaded_answer = threads[0].newest_message().unwrap();
    assert_eq!(answer.message_id, loaded_answer.message_id);
    assert_eq!(Some("alice"), loaded_answer.user.as_ref().map(|u| u.username.as_str()));

    assert_eq!(Some(second.message_id), threads[1].root().map(|m| m.message_id));
    assert_eq!(0, threads[1].answer_count());
}

fn list_query(vis: Visibility) -> ThreadQuery {
    ThreadQuery::new()
        .visibility(vis)
        .include_archived(false)
        .order(SortThreads::Descending)
        .with_tags(true)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_shows_sticky_threads_on_every_page(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let sticky = ThreadBuilder::new()
        .forum(&forum)
        .sticky(true)
        .created_at(hours_ago(10))
        .create(&db)
        .await;

    let mut normal = vec![];
    for hours in 1..=5 {
        let thread = ThreadBuilder::new()
            .forum(&forum)
            .created_at(hours_ago(hours))
            .create(&db)
            .await;
        normal.push(thread.thread_id);
    }

    let vis = visibility(vec![forum.forum_id], None);

    let first = list_query(vis.clone())
        .fetch_page(None, Some(3), &db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vec![sticky.thread_id, normal[0], normal[1]], thread_ids(&first.threads));
    assert_eq!((5, 3, 2), (first.total, first.pages, first.per_page));

    let second = list_query(vis.clone())
        .fetch_page(Some(2), Some(3), &db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vec![sticky.thread_id, normal[2], normal[3]], thread_ids(&second.threads));

    let third = list_query(vis)
        .fetch_page(Some(3), Some(3), &db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vec![sticky.thread_id, normal[4]], thread_ids(&third.threads));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_without_paging_returns_all_threads(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;

    for hours in 1..=5 {
        ThreadBuilder::new()
            .forum(&forum)
            .created_at(hours_ago(hours))
            .create(&db)
            .await;
    }

    let vis = visibility(vec![forum.forum_id], None);

    let page = list_query(vis).fetch_page(None, None, &db).await.unwrap().unwrap();

    assert_eq!(5, page.threads.len());
    assert_eq!((5, 1), (page.total, page.pages));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_restricts_to_forums(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let other_forum = ForumBuilder::new().create(&db).await;

    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    ThreadBuilder::new().forum(&other_forum).create(&db).await;
    ThreadBuilder::new().forum(&forum).archived(true).create(&db).await;

    let vis = visibility(vec![forum.forum_id], None);
    let page = list_query(vis).fetch_page(None, Some(3), &db).await.unwrap().unwrap();

    assert_eq!(vec![thread.thread_id], thread_ids(&page.threads));
    assert_eq!(1, page.total);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_hides_read_threads(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;

    let read = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(read.message_id)
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&read)
        .deleted(true)
        .flags(Flags {
            reason: Some("spam".to_owned()),
            mentions: vec![],
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            custom_reason: None,
        })
        .create(&db)
        .await;

    let unread = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], Some(user.user_id));

    let all = list_query(vis.clone())
        .fetch_page(None, Some(3), &db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vec![read.thread_id, unread.thread_id], thread_ids(&all.threads));

    let page = list_query(vis)
        .hide_read(true)
        .fetch_page(None, Some(3), &db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(vec![unread.thread_id], thread_ids(&page.threads));
    assert_eq!(1, page.total);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_loads_tags(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let css = TagBuilder::new().tag_name("css").create(&db).await;
    let html = TagBuilder::new().tag_name("html").create(&db).await;

    MessageTagBuilder::new()
        .message_id(thread.message_id)
        .tag(&html)
        .create(&db)
        .await;
    MessageTagBuilder::new()
        .message_id(thread.message_id)
        .tag(&css)
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], None);
    let page = list_query(vis).fetch_page(None, Some(3), &db).await.unwrap().unwrap();

    let tag_ids = page.threads[0]
        .root()
        .unwrap()
        .tags
        .iter()
        .map(|tag| tag.tag_id)
        .collect::<Vec<_>>();

    assert_eq!(vec![css.tag_id, html.tag_id], tag_ids);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_with_view_all_shows_everything_but_keeps_paging(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;

    let read = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(read.message_id)
        .create(&db)
        .await;

    let invisible = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&invisible)
        .create(&db)
        .await;

    let deleted = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(3))
        .message(MessageBuilder::new().deleted(true))
        .create(&db)
        .await;

    let paged_out = ThreadBuilder::new()
        .forum(&forum)
        .created_at(hours_ago(4))
        .create(&db)
        .await;

    let vis = Visibility {
        forum_ids: vec![forum.forum_id],
        user_id: Some(user.user_id),
        view_all_forum_ids: vec![forum.forum_id],
        deleted: Deleted::Hide,
    };

    let page = list_query(vis.clone())
        .hide_read(true)
        .fetch_page(None, Some(3), &db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(vec![read.thread_id, invisible.thread_id, deleted.thread_id], thread_ids(&page.threads));
    assert_eq!((4, 2), (page.total, page.pages));

    let second = list_query(vis)
        .hide_read(true)
        .fetch_page(Some(2), Some(3), &db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(vec![paged_out.thread_id], thread_ids(&second.threads));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_returns_none_for_pages_past_the_end(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;

    for hours in 1..=4 {
        ThreadBuilder::new()
            .forum(&forum)
            .created_at(hours_ago(hours))
            .create(&db)
            .await;
    }

    let vis = visibility(vec![forum.forum_id], None);

    for page in [3, i64::MAX] {
        let result = list_query(vis.clone())
            .fetch_page(Some(page), Some(3), &db)
            .await
            .unwrap();

        assert!(result.is_none(), "page {page} should not exist");
    }

    let last = list_query(vis.clone())
        .fetch_page(Some(2), Some(3), &db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(1, last.threads.len());

    let without_paging = list_query(vis).fetch_page(Some(2), None, &db).await.unwrap();
    assert!(without_paging.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_threads_has_one_page_for_empty_forums(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let vis = visibility(vec![forum.forum_id], None);

    let first = list_query(vis.clone())
        .fetch_page(None, Some(3), &db)
        .await
        .unwrap()
        .unwrap();
    assert!(first.threads.is_empty());
    assert_eq!((0, 1), (first.total, first.pages));

    let second = list_query(vis).fetch_page(Some(2), Some(3), &db).await.unwrap();
    assert!(second.is_none());
}

fn slug_query(vis: Visibility, slug: &str) -> ThreadQuery {
    ThreadQuery::new()
        .visibility(vis)
        .slug(slug)
        .hide_invisible(false)
        .with_tags(true)
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_query_loads_thread_with_messages(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/some-thread")
        .create(&db)
        .await;
    ThreadBuilder::new().forum(&forum).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;

    let vis = visibility(vec![forum.forum_id], None);
    let found = slug_query(vis, "/2023/nov/17/some-thread")
        .fetch_optional(&db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(thread.thread_id, found.thread_id);
    assert_eq!(Some(answer.message_id), found.newest_message().map(|m| m.message_id));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_query_restricts_to_forums(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let other_forum = ForumBuilder::new().create(&db).await;
    ThreadBuilder::new()
        .forum(&other_forum)
        .slug("/2023/nov/17/other-forum")
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], None);
    let found = slug_query(vis, "/2023/nov/17/other-forum")
        .fetch_optional(&db)
        .await
        .unwrap();

    assert!(found.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_query_finds_invisible_threads_when_not_hidden(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/invisible")
        .create(&db)
        .await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], Some(user.user_id));

    let found = slug_query(vis.clone(), "/2023/nov/17/invisible")
        .fetch_optional(&db)
        .await
        .unwrap();
    assert_eq!(Some((thread.thread_id, true)), found.map(|t| (t.thread_id, t.is_invisible)));

    let hidden = slug_query(vis, "/2023/nov/17/invisible")
        .hide_invisible(true)
        .fetch_optional(&db)
        .await
        .unwrap();
    assert!(hidden.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_query_finds_read_threads(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/read")
        .create(&db)
        .await;
    ReadMessageBuilder::new()
        .user(&user)
        .message_id(thread.message_id)
        .create(&db)
        .await;
    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .state(OpenClose::Closed)
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], Some(user.user_id));
    let found = slug_query(vis, "/2023/nov/17/read")
        .fetch_optional(&db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(Some(OpenClose::Closed), found.open_state);
    assert!(found.root().unwrap().is_read);
    assert!(found.first_unread().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_query_respects_include_archived(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/archived")
        .archived(true)
        .create(&db)
        .await;

    let vis = visibility(vec![forum.forum_id], None);

    let found = slug_query(vis.clone(), "/2023/nov/17/archived")
        .fetch_optional(&db)
        .await
        .unwrap();
    assert_eq!(Some(thread.thread_id), found.map(|t| t.thread_id));

    let excluded = slug_query(vis, "/2023/nov/17/archived")
        .include_archived(false)
        .fetch_optional(&db)
        .await
        .unwrap();
    assert!(excluded.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_query_respects_deleted_setting(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let with_reason = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/with-reason")
        .message(MessageBuilder::new().deleted(true).flags(Flags {
            reason: Some("spam".to_owned()),
            mentions: vec![],
            no_answer_admin: None,
            no_answer: false,
            accepted: false,
            flagged: None,
            flagged_dup_url: None,
            custom_reason: None,
        }))
        .create(&db)
        .await;
    let without_reason = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/17/without-reason")
        .message(MessageBuilder::new().deleted(true))
        .create(&db)
        .await;

    let hide = Visibility {
        forum_ids: vec![forum.forum_id],
        deleted: Deleted::Hide,
        user_id: None,
        view_all_forum_ids: vec![],
    };
    let show = Visibility {
        deleted: Deleted::ShowWithReason,
        ..hide.clone()
    };
    let view_all = Visibility {
        view_all_forum_ids: vec![forum.forum_id],
        ..hide.clone()
    };

    let found = slug_query(hide.clone(), "/2023/nov/17/with-reason")
        .fetch_optional(&db)
        .await
        .unwrap();
    assert!(found.is_none());

    let found = slug_query(show.clone(), "/2023/nov/17/with-reason")
        .fetch_optional(&db)
        .await
        .unwrap();
    assert_eq!(Some(with_reason.thread_id), found.map(|t| t.thread_id));

    let found = slug_query(show, "/2023/nov/17/without-reason")
        .fetch_optional(&db)
        .await
        .unwrap();
    assert!(found.is_none());

    let found = slug_query(view_all, "/2023/nov/17/without-reason")
        .fetch_optional(&db)
        .await
        .unwrap();
    assert_eq!(Some(without_reason.thread_id), found.map(|t| t.thread_id));
}

async fn stored_open_state(thread: &Thread, user_id: i64, db: &PgPool) -> Option<OpenClose> {
    sqlx::query_scalar("SELECT state FROM opened_closed_threads WHERE thread_id = $1 AND user_id = $2")
        .bind(thread.thread_id)
        .bind(user_id)
        .fetch_optional(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn open_thread_deletes_state_when_auto_is_open(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .state(OpenClose::Closed)
        .create(&db)
        .await;

    threads::open_thread(thread.thread_id, user.user_id, OpenClose::Open, &db)
        .await
        .unwrap();

    assert_eq!(None, stored_open_state(&thread, user.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn open_thread_overwrites_existing_state(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .state(OpenClose::Closed)
        .create(&db)
        .await;

    threads::open_thread(thread.thread_id, user.user_id, OpenClose::Closed, &db)
        .await
        .unwrap();

    assert_eq!(Some(OpenClose::Open), stored_open_state(&thread, user.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn close_thread_deletes_state_when_auto_is_closed(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .state(OpenClose::Open)
        .create(&db)
        .await;

    threads::close_thread(thread.thread_id, user.user_id, OpenClose::Closed, &db)
        .await
        .unwrap();

    assert_eq!(None, stored_open_state(&thread, user.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn close_thread_overwrites_existing_state(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    OpenedClosedThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .state(OpenClose::Open)
        .create(&db)
        .await;

    threads::close_thread(thread.thread_id, user.user_id, OpenClose::Open, &db)
        .await
        .unwrap();

    assert_eq!(Some(OpenClose::Closed), stored_open_state(&thread, user.user_id, &db).await);
}

async fn is_hidden(thread: &Thread, user_id: i64, db: &PgPool) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invisible_threads WHERE thread_id = $1 AND user_id = $2)")
        .bind(thread.thread_id)
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unhide_thread_only_affects_given_user(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let other = UserBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().create(&db).await;
    InvisibleThreadBuilder::new()
        .user(&user)
        .thread(&thread)
        .create(&db)
        .await;
    InvisibleThreadBuilder::new()
        .user(&other)
        .thread(&thread)
        .create(&db)
        .await;

    threads::unhide_thread(thread.thread_id, user.user_id, &db)
        .await
        .unwrap();

    assert!(!is_hidden(&thread, user.user_id, &db).await);
    assert!(is_hidden(&thread, other.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn unanswered_with_view_all_counts_deleted_answers_only_in_listed_forums(db: PgPool) {
    let moderated = ForumBuilder::new().create(&db).await;
    let other = ForumBuilder::new().create(&db).await;

    let moderated_thread = ThreadBuilder::new()
        .forum(&moderated)
        .created_at(hours_ago(1))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&moderated_thread)
        .deleted(true)
        .create(&db)
        .await;

    let other_thread = ThreadBuilder::new()
        .forum(&other)
        .created_at(hours_ago(2))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&other_thread)
        .deleted(true)
        .create(&db)
        .await;

    let vis = Visibility {
        view_all_forum_ids: vec![moderated.forum_id],
        ..visibility(vec![moderated.forum_id, other.forum_id], None)
    };
    let threads = ThreadQuery::new()
        .visibility(vis)
        .unanswered(true)
        .order(SortThreads::Descending)
        .limit(10)
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(vec![other_thread.thread_id], thread_ids(&threads));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archive_range_with_view_all_includes_deleted_threads_only_in_listed_forums(db: PgPool) {
    let moderated = ForumBuilder::new().create(&db).await;
    let other = ForumBuilder::new().create(&db).await;

    ThreadBuilder::new()
        .forum(&moderated)
        .created_at(jiff::civil::date(2022, 6, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let moderated_deleted = ThreadBuilder::new()
        .forum(&moderated)
        .created_at(jiff::civil::date(2021, 3, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let other_deleted = ThreadBuilder::new()
        .forum(&other)
        .created_at(jiff::civil::date(2020, 1, 1).at(12, 0, 0, 0))
        .create(&db)
        .await;

    sqlx::query("UPDATE threads SET deleted = true WHERE thread_id = ANY($1)")
        .bind(vec![moderated_deleted.thread_id, other_deleted.thread_id])
        .execute(&db)
        .await
        .unwrap();

    let vis = Visibility {
        view_all_forum_ids: vec![moderated.forum_id],
        ..visibility(vec![moderated.forum_id, other.forum_id], None)
    };
    let range = threads::archive::range(&vis, &db).await.unwrap();

    assert_eq!(Some((jiff::civil::date(2021, 3, 1), jiff::civil::date(2022, 6, 1))), range);
}
