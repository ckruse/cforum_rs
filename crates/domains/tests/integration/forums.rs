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

use cf_domains::forums::{self, DeleteForumJob, ForumStatsJob};
use cf_domains::notifications::ObjectType;
use cf_fixtures::{
    ForumBuilder, MessageBuilder, MessageTagBuilder, NotificationBuilder, SearchDocumentBuilder, SearchSectionBuilder,
    TagBuilder, ThreadBuilder, UserBuilder,
};
use cf_jobs::WorkerJob;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn utc(offset: SignedDuration) -> DateTime {
    (Timestamp::now() + offset)
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .into()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn stats_job_counts_threads_and_messages(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    MessageBuilder::new().thread(&thread).create(&db).await;
    MessageBuilder::new().thread(&thread).deleted(true).create(&db).await;

    ForumStatsJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<ForumStatsJob>())
        .await
        .expect("job should succeed");

    let totals: (i64, i64) =
        sqlx::query_as("SELECT SUM(threads)::bigint, SUM(messages)::bigint FROM forum_stats WHERE forum_id = $1")
            .bind(forum.forum_id)
            .fetch_one(&db)
            .await
            .unwrap();

    assert_eq!((1, 2), totals);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn period_skips_deleted_messages_and_drafts(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let rey = UserBuilder::new().username("Rey").create(&db).await;
    let kylo = UserBuilder::new().username("Kylo").create(&db).await;
    let css = TagBuilder::new().tag_name("css").create(&db).await;

    let thread = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().user_id(rey.user_id).author("Rey"))
        .create(&db)
        .await;
    MessageBuilder::new()
        .thread(&thread)
        .user_id(rey.user_id)
        .author("Rey")
        .create(&db)
        .await;

    for message in [MessageBuilder::new().deleted(true), MessageBuilder::new().draft(true)] {
        let hidden = message
            .thread(&thread)
            .user_id(kylo.user_id)
            .author("Kylo")
            .create(&db)
            .await;
        MessageTagBuilder::new().tag(&css).message(&hidden).create(&db).await;
    }

    MessageTagBuilder::new()
        .tag(&css)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    let mut conn = db.acquire().await.unwrap();
    let period = forums::period(
        &[forum.forum_id],
        utc(SignedDuration::from_hours(-1)),
        utc(SignedDuration::from_hours(1)),
        &mut conn,
    )
    .await
    .unwrap();

    assert_eq!((2, 1, 1), (period.messages, period.threads, period.authors));
    assert_eq!(
        vec![("css".to_owned(), 1)],
        period
            .tags
            .into_iter()
            .map(|t| (t.tag_name, t.count))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        vec![("Rey".to_owned(), 2)],
        period
            .users
            .into_iter()
            .map(|u| (u.username, u.count))
            .collect::<Vec<_>>()
    );
}

async fn forum_exists(forum_id: i64, db: &PgPool) -> bool {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM forums WHERE forum_id = $1)")
        .bind(forum_id)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn count(table: &'static str, forum_id: i64, db: &PgPool) -> i64 {
    let sql = match table {
        "threads" => "SELECT COUNT(*) FROM threads WHERE forum_id = $1",
        "search_documents" => "SELECT COUNT(*) FROM search_documents WHERE forum_id = $1",
        "search_sections" => "SELECT COUNT(*) FROM search_sections WHERE forum_id = $1",
        _ => "SELECT COUNT(*) FROM messages WHERE forum_id = $1",
    };

    sqlx::query_scalar(sql).bind(forum_id).fetch_one(db).await.unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_forum_job_removes_marked_forum_with_contents(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let other = ForumBuilder::new().create(&db).await;
    let admin = UserBuilder::new().admin(true).create(&db).await;

    for _ in 0..3 {
        let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
        let message = MessageBuilder::new().thread(&thread).create(&db).await;
        NotificationBuilder::new()
            .recipient(&admin)
            .oid(message.message_id)
            .otype(ObjectType::MessageAnswer)
            .create(&db)
            .await;
    }

    let kept = ThreadBuilder::new().forum(&other).create(&db).await;
    MessageBuilder::new().thread(&kept).create(&db).await;

    let section = SearchSectionBuilder::new().forum(&forum).create(&db).await;
    let kept_section = SearchSectionBuilder::new().forum(&other).create(&db).await;
    SearchDocumentBuilder::new().section(&section).create(&db).await;
    SearchDocumentBuilder::new().section(&section).create(&db).await;
    SearchDocumentBuilder::new().section(&kept_section).create(&db).await;

    let kept_messages = count("messages", other.forum_id, &db).await;

    let mut conn = db.acquire().await.unwrap();
    let marked = forums::start_forum_deletion(forum.forum_id, admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert!(marked.in_deletion);
    assert!(!marked.active);
    assert!(!marked.visible);

    let state = cf_fixtures::app_state(db.clone()).await;
    assert!(state.forums().iter().all(|f| f.forum_id != forum.forum_id));

    DeleteForumJob {
        forum_id: forum.forum_id,
    }
    .execute(state, &cf_fixtures::job_model::<DeleteForumJob>())
    .await
    .expect("job should succeed");

    assert!(!forum_exists(forum.forum_id, &db).await);
    assert_eq!(0, count("threads", forum.forum_id, &db).await);
    assert_eq!(0, count("messages", forum.forum_id, &db).await);
    assert_eq!(1, count("threads", other.forum_id, &db).await);
    assert_eq!(kept_messages, count("messages", other.forum_id, &db).await);
    assert_eq!(0, count("search_documents", forum.forum_id, &db).await);
    assert_eq!(0, count("search_sections", forum.forum_id, &db).await);
    assert_eq!(1, count("search_documents", other.forum_id, &db).await);
    assert_eq!(1, count("search_sections", other.forum_id, &db).await);

    let notifications: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(0, notifications);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_forum_job_keeps_unmarked_forum(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    ThreadBuilder::new().forum(&forum).create(&db).await;

    DeleteForumJob {
        forum_id: forum.forum_id,
    }
    .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<DeleteForumJob>())
    .await
    .expect("job should succeed");

    assert!(forum_exists(forum.forum_id, &db).await);
    assert_eq!(1, count("threads", forum.forum_id, &db).await);
}
