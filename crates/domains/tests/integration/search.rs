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

use cf_domains::forums::ForumType;
use cf_domains::groups::AccessLevel;
use cf_domains::paths;
use cf_domains::search::finder::{self, Filter, Order};
use cf_domains::search::{self, Document, IndexMessageJob, ReindexMessagesJob, query, sections};
use cf_domains::threads::moderation;
use cf_fixtures::{
    ForumBuilder, MessageBuilder, MessageTagBuilder, SearchSectionBuilder, TagBuilder, ThreadBuilder, UserBuilder,
};
use cf_jobs::{EnqueueOpts, WorkerJob};
use jiff::ToSpan;
use jiff::civil::date;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct StoredDocument {
    reference_id: Option<i64>,
    title: String,
    content: String,
    url: String,
    tags: Vec<String>,
}

async fn documents(db: &PgPool) -> Vec<StoredDocument> {
    sqlx::query_as("SELECT reference_id, title, content, url, tags FROM search_documents")
        .fetch_all(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn indexes_messages_once(db: PgPool) {
    let forum = ForumBuilder::new()
        .name("SELFHTML")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let message = MessageBuilder::new()
        .subject("Flexbox")
        .content("Wie *zentriere* ich `<div>`?");
    let thread = ThreadBuilder::new().forum(&forum).message(message).create(&db).await;
    let tag = TagBuilder::new().tag_name("CSS").slug("css").create(&db).await;
    MessageTagBuilder::new()
        .tag(&tag)
        .message_id(thread.message_id)
        .create(&db)
        .await;

    let state = cf_fixtures::app_state(db.clone()).await;
    let job = IndexMessageJob {
        message_id: thread.message_id,
    };

    for _ in 0..2 {
        job.execute(state.clone(), &cf_fixtures::job_model::<IndexMessageJob>())
            .await
            .expect("message should be indexed");
    }

    let expected = StoredDocument {
        reference_id: Some(thread.message_id),
        title: "Flexbox".to_owned(),
        content: "Wie zentriere ich  div ?\n".to_owned(),
        url: paths::message_url(&state.config, Some(&forum), &thread, thread.message_id),
        tags: vec!["css".to_owned()],
    };

    assert_eq!(vec![expected], documents(&db).await);

    let forum_sections = state
        .search_sections()
        .iter()
        .filter(|section| section.forum_id == Some(forum.forum_id))
        .count();
    assert_eq!(1, forum_sections);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn indexes_blog_articles_with_their_blog_url(db: PgPool) {
    let forum = ForumBuilder::new()
        .forum_type(ForumType::Blog)
        .host("blog.localhost")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2025/nov/05/article")
        .message(MessageBuilder::new().subject("Artikel"))
        .create(&db)
        .await;

    let state = cf_fixtures::app_state(db.clone()).await;
    IndexMessageJob {
        message_id: thread.message_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<IndexMessageJob>())
    .await
    .expect("article should be indexed");

    let urls = documents(&db).await.into_iter().map(|doc| doc.url).collect::<Vec<_>>();
    assert_eq!(vec![paths::blog_article_url(&state.config, &forum, &thread).unwrap()], urls);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn removes_documents_of_messages_that_are_no_longer_visible(db: PgPool) {
    let forum = ForumBuilder::new()
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;

    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let answer = MessageBuilder::new().thread(&thread).create(&db).await;

    let state = cf_fixtures::app_state(db.clone()).await;
    let model = cf_fixtures::job_model::<IndexMessageJob>();

    for message_id in [thread.message_id, answer.message_id] {
        IndexMessageJob { message_id }
            .execute(state.clone(), &model)
            .await
            .unwrap();
    }

    assert_eq!(2, documents(&db).await.len());

    sqlx::query!("UPDATE messages SET deleted = true WHERE message_id = $1", answer.message_id)
        .execute(&db)
        .await
        .unwrap();

    IndexMessageJob {
        message_id: answer.message_id,
    }
    .execute(state.clone(), &model)
    .await
    .unwrap();

    let remaining = documents(&db)
        .await
        .into_iter()
        .map(|document| document.reference_id)
        .collect::<Vec<_>>();

    assert_eq!(vec![Some(thread.message_id)], remaining);

    sqlx::query!("DELETE FROM threads WHERE thread_id = $1", thread.thread_id)
        .execute(&db)
        .await
        .unwrap();

    IndexMessageJob {
        message_id: thread.message_id,
    }
    .execute(state, &model)
    .await
    .unwrap();

    assert_eq!(Vec::<StoredDocument>::new(), documents(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn moving_a_thread_removes_its_document_from_the_old_section(db: PgPool) {
    let moderator = UserBuilder::new().create(&db).await;
    let from = ForumBuilder::new().slug("self").create(&db).await;
    let to = ForumBuilder::new().slug("html").create(&db).await;
    let thread = ThreadBuilder::new().forum(&from).create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;
    let model = cf_fixtures::job_model::<IndexMessageJob>();
    let job = IndexMessageJob {
        message_id: thread.message_id,
    };

    job.execute(state.clone(), &model).await.unwrap();

    let mut conn = db.acquire().await.unwrap();
    let _ = moderation::move_thread(&thread, &from, &to, moderator.user_id, &mut conn)
        .await
        .unwrap();

    job.execute(state.clone(), &model).await.unwrap();

    let new = sections::find_forum_section(&state.search_sections(), to.forum_id).expect("section should exist");
    let indexed: Vec<i32> = sqlx::query_scalar("SELECT search_section_id FROM search_documents")
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(vec![new], indexed);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn uses_sections_created_after_startup(db: PgPool) {
    let forum = ForumBuilder::new()
        .name("SELFHTML")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    let section_id = SearchSectionBuilder::new()
        .forum(&forum)
        .create(&db)
        .await
        .search_section_id;

    IndexMessageJob {
        message_id: thread.message_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<IndexMessageJob>())
    .await
    .expect("message should be indexed");

    let indexed: Vec<i32> = sqlx::query_scalar("SELECT search_section_id FROM search_documents")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(vec![section_id], indexed);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn indexes_into_new_section_while_old_one_is_deleted(db: PgPool) {
    let forum = ForumBuilder::new()
        .name("SELFHTML")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let old = SearchSectionBuilder::new()
        .forum(&forum)
        .in_deletion(true)
        .create(&db)
        .await
        .search_section_id;
    let state = cf_fixtures::app_state(db.clone()).await;

    IndexMessageJob {
        message_id: thread.message_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<IndexMessageJob>())
    .await
    .expect("message should be indexed");

    let new = sections::find_forum_section(&state.search_sections(), forum.forum_id).expect("section should exist");
    let indexed: Vec<i32> = sqlx::query_scalar("SELECT search_section_id FROM search_documents")
        .fetch_all(&db)
        .await
        .unwrap();

    assert_ne!(old, new);
    assert_eq!(vec![new], indexed);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reindexes_visible_messages_and_removes_deleted_ones(db: PgPool) {
    let forum = ForumBuilder::new()
        .name("SELFHTML")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let first = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Flexbox"))
        .create(&db)
        .await;
    let second = ThreadBuilder::new()
        .forum(&forum)
        .message(MessageBuilder::new().subject("Grid"))
        .create(&db)
        .await;
    let reply = MessageBuilder::new()
        .thread(&second)
        .subject("Antwort")
        .create(&db)
        .await;
    let state = cf_fixtures::app_state(db.clone()).await;

    ReindexMessagesJob::default()
        .execute(state.clone(), &cf_fixtures::job_model::<ReindexMessagesJob>())
        .await
        .expect("messages should be reindexed");

    sqlx::query("UPDATE messages SET deleted = true WHERE message_id = $1")
        .bind(reply.message_id)
        .execute(&db)
        .await
        .unwrap();

    ReindexMessagesJob::default()
        .execute(state.clone(), &cf_fixtures::job_model::<ReindexMessagesJob>())
        .await
        .expect("messages should be reindexed");

    let mut indexed = documents(&db)
        .await
        .into_iter()
        .filter_map(|document| document.reference_id)
        .collect::<Vec<_>>();
    indexed.sort_unstable();

    assert_eq!(vec![first.message_id, second.message_id], indexed);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn resumes_after_last_indexed_thread(db: PgPool) {
    let forum = ForumBuilder::new()
        .name("SELFHTML")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let first = ThreadBuilder::new().forum(&forum).create(&db).await;
    let second = ThreadBuilder::new().forum(&forum).create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    let job = ReindexMessagesJob {
        after_thread_id: first.thread_id,
        search_section_ids: Vec::new(),
    };

    let mut conn = db.acquire().await.unwrap();
    cf_jobs::enqueue(job, EnqueueOpts::default(), &mut conn).await.unwrap();
    let model = cf_jobs::get_next_job("default", &mut conn)
        .await
        .unwrap()
        .expect("job should be running");
    drop(conn);

    let job: ReindexMessagesJob = serde_json::from_value(model.payload.clone()).unwrap();
    job.execute(state.clone(), &model)
        .await
        .expect("messages should be reindexed");

    let indexed = documents(&db)
        .await
        .into_iter()
        .filter_map(|document| document.reference_id)
        .collect::<Vec<_>>();
    assert_eq!(vec![second.message_id], indexed);

    let payload: serde_json::Value = sqlx::query_scalar("SELECT payload FROM jobs WHERE id = $1")
        .bind(model.id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(serde_json::json!({ "after_thread_id": second.thread_id, "search_section_ids": [] }), payload);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reindexes_only_given_sections(db: PgPool) {
    let selfhtml = ForumBuilder::new()
        .name("SELFHTML")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let other = ForumBuilder::new()
        .name("Anderes")
        .guest_access(AccessLevel::Write)
        .user_access(AccessLevel::Write)
        .create(&db)
        .await;
    let indexed_thread = ThreadBuilder::new().forum(&selfhtml).create(&db).await;
    ThreadBuilder::new().forum(&other).create(&db).await;

    let section_id = SearchSectionBuilder::new()
        .forum(&selfhtml)
        .create(&db)
        .await
        .search_section_id;
    let state = cf_fixtures::app_state(db.clone()).await;

    ReindexMessagesJob {
        search_section_ids: vec![section_id],
        after_thread_id: 0,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<ReindexMessagesJob>())
    .await
    .expect("messages should be reindexed");

    let indexed = documents(&db)
        .await
        .into_iter()
        .filter_map(|document| document.reference_id)
        .collect::<Vec<_>>();
    assert_eq!(vec![indexed_thread.message_id], indexed);
}

async fn search_section(name: &str, db: &PgPool) -> i32 {
    let forum = ForumBuilder::new().name(name).create(db).await;

    sections::create_forum_section(&forum, db)
        .await
        .unwrap()
        .expect("section should be created")
        .search_section_id
}

async fn index_document(
    section_id: i32,
    reference_id: i64,
    author: &str,
    title: &str,
    content: &str,
    tags: &[&str],
    db: &PgPool,
) {
    let url = format!("https://example.org/{reference_id}");
    let tags = tags.iter().map(|tag| (*tag).to_owned()).collect::<Vec<_>>();
    let document = Document {
        section_id,
        reference_id,
        forum_id: None,
        user_id: None,
        url: &url,
        relevance: 10.0 - reference_id as f64,
        author,
        title,
        content,
        created_at: date(2025, 1, 1)
            .at(12, 0, 0, 0)
            .saturating_add(reference_id.days())
            .into(),
        tags: &tags,
    };

    search::upsert_document(&document, db).await.unwrap();
}

async fn titles(term: &str, sections: Vec<i32>, order: Order, db: &PgPool) -> Vec<String> {
    let filter = Filter {
        query: query::parse(term),
        sections,
        start: None,
        end: None,
    };
    let mut conn = db.acquire().await.unwrap();

    finder::search(&filter, order, 1, 10, &mut conn)
        .await
        .unwrap()
        .expect("first page exists")
        .hits
        .into_iter()
        .map(|hit| hit.title)
        .collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn finds_and_excludes_documents(db: PgPool) {
    let section = search_section("SELFHTML", &db).await;
    index_document(section, 1, "Alice", "Flexbox", "Wie zentriere ich ein div?", &["css"], &db).await;
    index_document(section, 2, "Bob", "Grid", "Ein Layout mit Grid", &["html"], &db).await;

    let sections = vec![section];

    assert_eq!(vec!["Flexbox"], titles("\"zentriere ich\"", sections.clone(), Order::Relevance, &db).await);
    assert!(
        titles("\"ich zentriere\"", sections.clone(), Order::Relevance, &db)
            .await
            .is_empty()
    );
    assert_eq!(vec!["Flexbox"], titles("\"WIE Zentriere\"", sections.clone(), Order::Relevance, &db).await);
    assert!(
        titles("div -\"ZENTRIERE ich\"", sections.clone(), Order::Relevance, &db)
            .await
            .is_empty()
    );
    assert_eq!(vec!["Grid"], titles("author:bob", sections.clone(), Order::Relevance, &db).await);
    assert_eq!(vec!["Flexbox"], titles("tag:CSS", sections.clone(), Order::Relevance, &db).await);
    assert_eq!(vec!["Grid"], titles("lay* -flexbox", sections, Order::Relevance, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn orders_by_relevance_or_date_within_the_sections(db: PgPool) {
    let section = search_section("SELFHTML", &db).await;
    let other_section = search_section("Anderes", &db).await;
    index_document(section, 1, "Alice", "Alt und relevant", "Tabellen", &[], &db).await;
    index_document(section, 2, "Alice", "Neu", "Tabellen", &[], &db).await;
    index_document(other_section, 3, "Alice", "Anderer Bereich", "Tabellen", &[], &db).await;

    assert_eq!(vec!["Alt und relevant", "Neu"], titles("tabellen", vec![section], Order::Relevance, &db).await);
    assert_eq!(vec!["Neu", "Alt und relevant"], titles("tabellen", vec![section], Order::Date, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn ranks_body_terms(db: PgPool) {
    let section = search_section("SELFHTML", &db).await;

    for (reference_id, title, content) in [(1, "Dicht", "Tabellen Tabellen Tabellen"), (2, "Dünn", "Tabellen")] {
        let url = format!("https://example.org/{reference_id}");
        let document = Document {
            section_id: section,
            reference_id,
            forum_id: None,
            user_id: None,
            url: &url,
            relevance: 1.0,
            author: "Alice",
            title,
            content,
            created_at: date(2025, 1, 1).at(12, 0, 0, 0).into(),
            tags: &[],
        };

        search::upsert_document(&document, &db).await.unwrap();
    }

    assert_eq!(vec!["Dicht", "Dünn"], titles("body:tabellen", vec![section], Order::Relevance, &db).await);
}
