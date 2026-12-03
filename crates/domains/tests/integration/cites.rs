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
use cf_domains::cites::{
    self, Cite, CiteArchiverJob, CiteChanges, CiteInput, CiteQuery, CiteVoteType, IndexCiteJob, NewCite,
    ReindexCitesJob,
};
use cf_domains::effects::Effects;
use cf_domains::paths;
use cf_domains::settings::Options;
use cf_fixtures::{CiteBuilder, CiteVoteBuilder, ForumBuilder, MessageBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::WorkerJob;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn cite_ids(cites: &[Cite]) -> Vec<i64> {
    cites.iter().map(|c| c.cite_id).collect()
}

async fn vote_types(cite_id: i64, db: &PgPool) -> Vec<Option<CiteVoteType>> {
    let cite = CiteQuery::new()
        .cite_id(cite_id)
        .with_votes(true)
        .fetch_optional(db)
        .await
        .unwrap()
        .unwrap();

    cite.votes.into_iter().map(|v| v.vote_type).collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn filters_by_archived_state_newest_first(db: PgPool) {
    let older = CiteBuilder::new().archived(true).create(&db).await;
    let newer = CiteBuilder::new().archived(true).create(&db).await;
    CiteBuilder::new().create(&db).await;

    let cites = CiteQuery::new().archived(true).fetch_all(&db).await.unwrap();

    assert_eq!(cite_ids(&cites), vec![newer.cite_id, older.cite_id]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn not_voted_by_skips_voted_cites(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let voted = CiteBuilder::new().create(&db).await;
    let undecided = CiteBuilder::new().create(&db).await;
    CiteVoteBuilder::new().cite(&voted).user(&user).create(&db).await;

    let cites = CiteQuery::new()
        .not_voted_by(user.user_id)
        .fetch_all(&db)
        .await
        .unwrap();

    assert_eq!(cite_ids(&cites), vec![undecided.cite_id]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn fetch_page_paginates_and_rejects_overflow(db: PgPool) {
    let first = CiteBuilder::new().create(&db).await;
    let second = CiteBuilder::new().create(&db).await;
    let third = CiteBuilder::new().create(&db).await;

    let page = CiteQuery::new().fetch_page(Some(1), 2, &db).await.unwrap().unwrap();
    assert_eq!(cite_ids(&page.cites), vec![third.cite_id, second.cite_id]);
    assert_eq!((page.total, page.pages), (3, 2));

    let page = CiteQuery::new().fetch_page(Some(2), 2, &db).await.unwrap().unwrap();
    assert_eq!(cite_ids(&page.cites), vec![first.cite_id]);

    assert!(CiteQuery::new().fetch_page(Some(3), 2, &db).await.unwrap().is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn loads_relations_only_when_requested(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let creator = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;

    let cite = CiteBuilder::new()
        .user(&user)
        .creator(&creator)
        .message(&message)
        .create(&db)
        .await;
    CiteVoteBuilder::new().cite(&cite).user(&voter).create(&db).await;

    let loaded = CiteQuery::new()
        .cite_id(cite.cite_id)
        .with_votes(true)
        .with_users(true)
        .with_message(true)
        .fetch_optional(&db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(loaded.votes.iter().map(|v| v.user_id).collect::<Vec<_>>(), vec![voter.user_id]);
    assert_eq!(loaded.user.map(|u| u.user_id), Some(user.user_id));
    assert_eq!(loaded.creator_user.map(|u| u.user_id), Some(creator.user_id));

    let loaded_message = loaded.message.unwrap();
    assert_eq!(loaded_message.message.message_id, message.message_id);
    assert_eq!(loaded_message.thread.thread_id, thread.thread_id);

    let bare = CiteQuery::new()
        .cite_id(cite.cite_id)
        .fetch_optional(&db)
        .await
        .unwrap()
        .unwrap();

    assert!(bare.votes.is_empty());
    assert!(bare.user.is_none());
    assert!(bare.creator_user.is_none());
    assert!(bare.message.is_none());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn vote_sets_replaces_and_withdraws_votes(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let cite = CiteBuilder::new().create(&db).await;

    cites::vote(cite.cite_id, user.user_id, CiteVoteType::Up, &db)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Up)]);

    cites::vote(cite.cite_id, user.user_id, CiteVoteType::Down, &db)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Down)]);

    cites::vote(cite.cite_id, user.user_id, CiteVoteType::Down, &db)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Down)]);

    cites::withdraw_vote(cite.cite_id, user.user_id, CiteVoteType::Up, &db)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Down)]);

    cites::withdraw_vote(cite.cite_id, user.user_id, CiteVoteType::Down, &db)
        .await
        .unwrap();
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_takes_author_from_quoted_message_and_upvotes(db: PgPool) {
    let config = cf_fixtures::config();
    let author = UserBuilder::new().create(&db).await;
    let creator = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().slug("html").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2024/nov/23/zitat")
        .create(&db)
        .await;
    let message = MessageBuilder::new()
        .thread(&thread)
        .user_id(author.user_id)
        .create(&db)
        .await;

    let input = CiteInput {
        url: cf_domains::paths::message_url(&config, Some(&forum), &thread, message.message_id),
        author: String::new(),
        cite: "Ein Zitat".to_owned(),
    };

    let new_cite = NewCite {
        input,
        creator: creator.username.clone(),
        creator_user_id: creator.user_id,
    };

    let mut conn = db.acquire().await.unwrap();
    let cite = cites::create(&new_cite, &config, &Options::default(), &[forum.forum_id], &mut conn)
        .await
        .unwrap();

    assert_eq!(
        (cite.author.as_str(), cite.user_id, cite.message_id, cite.cite_date),
        (message.author.as_str(), Some(author.user_id), Some(message.message_id), message.created_at)
    );
    assert_eq!(vote_types(cite.cite_id, &db).await, vec![Some(CiteVoteType::Up)]);

    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'cites' AND relid = $1 AND act = 'create'")
            .bind(cite.cite_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(audits, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_with_external_url_unlinks_message(db: PgPool) {
    let config = cf_fixtures::config();
    let admin = UserBuilder::new().create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let cite = CiteBuilder::new().message(&message).create(&db).await;

    let changes = CiteChanges {
        input: CiteInput {
            url: "https://example.org/".to_owned(),
            author: "Jemand".to_owned(),
            cite: "Geändert".to_owned(),
        },
        creator: "Einreicher".to_owned(),
    };

    let mut conn = db.acquire().await.unwrap();
    let updated =
        cites::update(&cite, &changes, admin.user_id, &config, &Options::default(), &[forum.forum_id], &mut conn)
            .await
            .unwrap();

    assert_eq!(
        (updated.url.as_str(), updated.author.as_str(), updated.message_id, updated.user_id),
        ("https://example.org/", "Jemand", None, None)
    );

    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'cites' AND relid = $1 AND act = 'update'")
            .bind(cite.cite_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(audits, 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_removes_cite_with_votes_and_audits(db: PgPool) {
    let admin = UserBuilder::new().create(&db).await;
    let voter = UserBuilder::new().create(&db).await;
    let cite = CiteBuilder::new().create(&db).await;
    CiteVoteBuilder::new().cite(&cite).user(&voter).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let effects = cites::delete(&cite, admin.user_id, &mut conn).await.unwrap();

    assert_eq!(effects, Effects::new());

    assert!(
        CiteQuery::new()
            .cite_id(cite.cite_id)
            .fetch_optional(&db)
            .await
            .unwrap()
            .is_none()
    );

    let votes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cites_votes WHERE cite_id = $1")
        .bind(cite.cite_id)
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(votes, 0);

    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM auditing WHERE relation = 'cites' AND relid = $1 AND act = 'destroy'")
            .bind(cite.cite_id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(audits, 1);
}

fn weeks_ago(weeks: i64) -> DateTime {
    (Timestamp::now() - SignedDuration::from_hours(weeks * 7 * 24))
        .to_zoned_datetime(TimeZone::UTC)
        .datetime()
        .into()
}

async fn cite_documents(db: &PgPool) -> Vec<(Option<i64>, String, String)> {
    sqlx::query_as(
        r#"
        SELECT d.reference_id, d.title, d.url
        FROM search_documents d
        INNER JOIN search_sections s USING (search_section_id)
        WHERE s.section_type = 'cites'
        ORDER BY d.reference_id
        "#,
    )
    .fetch_all(db)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archiver_archives_upvoted_and_discards_unvoted_old_cites(db: PgPool) {
    let voter = UserBuilder::new().create(&db).await;
    let upvoted = CiteBuilder::new().created_at(weeks_ago(3)).create(&db).await;
    CiteVoteBuilder::new().cite(&upvoted).user(&voter).create(&db).await;
    let unvoted = CiteBuilder::new().created_at(weeks_ago(3)).create(&db).await;
    let young = CiteBuilder::new().create(&db).await;

    CiteArchiverJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<CiteArchiverJob>())
        .await
        .expect("job should succeed");

    let remaining: Vec<(i64, bool)> = sqlx::query_as("SELECT cite_id, archived FROM cites ORDER BY cite_id")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(remaining, vec![(upvoted.cite_id, true), (young.cite_id, false)]);

    let audits: Vec<(i64, String)> =
        sqlx::query_as("SELECT relid, act FROM auditing WHERE relation = 'cites' ORDER BY relid")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        audits,
        vec![
            (upvoted.cite_id, "archive".to_owned()),
            (unvoted.cite_id, "archive-del".to_owned())
        ]
    );

    let jobs: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = 'IndexCiteJob' ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();

    assert_eq!(
        jobs,
        vec![
            serde_json::json!({ "cite_id": upvoted.cite_id }),
            serde_json::json!({ "cite_id": unvoted.cite_id })
        ]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_cite_job_creates_section_and_document(db: PgPool) {
    let cite = CiteBuilder::new().create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    IndexCiteJob { cite_id: cite.cite_id }
        .execute(state.clone(), &cf_fixtures::job_model::<IndexCiteJob>())
        .await
        .expect("cite should be indexed");

    assert_eq!(
        cite_documents(&db).await,
        vec![(Some(cite.cite_id), format!("Zitat #{}", cite.cite_id), paths::cite_url(&state.config, cite.cite_id))]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn index_cite_job_removes_documents_of_deleted_cites(db: PgPool) {
    let cite = CiteBuilder::new().create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;
    let job = IndexCiteJob { cite_id: cite.cite_id };
    let model = cf_fixtures::job_model::<IndexCiteJob>();

    job.execute(state.clone(), &model).await.unwrap();

    sqlx::query("DELETE FROM cites WHERE cite_id = $1")
        .bind(cite.cite_id)
        .execute(&db)
        .await
        .unwrap();

    job.execute(state, &model).await.unwrap();

    assert!(cite_documents(&db).await.is_empty());
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn reindex_cites_job_indexes_cites_and_removes_orphans(db: PgPool) {
    let orphan = CiteBuilder::new().create(&db).await;
    let cite = CiteBuilder::new().create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;

    IndexCiteJob {
        cite_id: orphan.cite_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<IndexCiteJob>())
    .await
    .expect("cite should be indexed");

    sqlx::query("DELETE FROM cites WHERE cite_id = $1")
        .bind(orphan.cite_id)
        .execute(&db)
        .await
        .unwrap();

    ReindexCitesJob::default()
        .execute(state.clone(), &cf_fixtures::job_model::<ReindexCitesJob>())
        .await
        .expect("cites should be reindexed");

    let ids = cite_documents(&db)
        .await
        .into_iter()
        .map(|(id, _, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![Some(cite.cite_id)]);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_rejects_invalid_input(db: PgPool) {
    let creator = UserBuilder::new().create(&db).await;
    let new_cite = NewCite {
        input: CiteInput {
            url: "https://example.org/".to_owned(),
            author: "Jemand".to_owned(),
            cite: String::new(),
        },
        creator: creator.username.clone(),
        creator_user_id: creator.user_id,
    };

    let mut conn = db.acquire().await.unwrap();
    let result = cites::create(&new_cite, &cf_fixtures::config(), &Options::default(), &[], &mut conn).await;

    assert!(matches!(result, Err(CoreError::Validation(_))));
}
