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

use std::time::Duration;

use cf_core::CoreError;
use cf_domains::forums::Forum;
use cf_domains::messages::create::{CreateOptions, NewMessage};
use cf_domains::settings::Autosubscribe;
use cf_domains::tags::{self, ResolvedTags};
use cf_domains::threads::create;
use cf_domains::threads::slug::thread_slug;
use cf_fixtures::{ForumBuilder, OptionsBuilder, TagBuilder, ThreadBuilder};
use jiff::Timestamp;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn new_thread(subject: &str) -> NewMessage {
    NewMessage {
        subject: subject.to_owned(),
        author: "Hans Hase".to_owned(),
        content: "Wie zentriere ich ein Element?".to_owned(),
        email: String::new(),
        homepage: String::new(),
        problematic_site: String::new(),
        tags: Vec::new(),
        user_id: None,
        uuid: None,
    }
}

async fn create(forum: &Forum, subject: &str, db: &PgPool) -> Result<cf_domains::threads::Thread, CoreError> {
    let mut conn = db.acquire().await.unwrap();

    create::create_thread(
        forum,
        &new_thread(subject),
        &ResolvedTags::default(),
        &[],
        CreateOptions {
            create_tags: false,
            autosubscribe: Autosubscribe::No,
            settings: &OptionsBuilder::new().min_tags_per_message(None).build(),
        },
        &mut conn,
    )
    .await
    .map(|(thread, _)| thread)
}

async fn thread_count(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM threads")
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_conflicts_are_retried(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let taken = thread_slug(Timestamp::now(), "Belegt", 0);
    ThreadBuilder::new().forum(&forum).slug(&taken).create(&db).await;

    let thread = create(&forum, "Belegt", &db).await.unwrap();

    assert_eq!(thread_slug(Timestamp::now(), "Belegt", 1), thread.slug);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn primary_key_conflicts_fail_instead_of_looping(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let existing = ThreadBuilder::new().forum(&forum).create(&db).await;

    sqlx::query("SELECT setval('threads_thread_id_seq', $1, false)")
        .bind(existing.thread_id)
        .execute(&db)
        .await
        .unwrap();

    let result = tokio::time::timeout(Duration::from_secs(5), create(&forum, "Neuer Thread", &db))
        .await
        .expect("create_thread must not loop");

    assert!(matches!(result, Err(CoreError::Sqlx(_))), "{result:?}");
    assert_eq!(1, thread_count(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn slug_attempts_are_limited(db: PgPool) {
    let forum = ForumBuilder::new().create(&db).await;
    let now = Timestamp::now();

    for attempt in 0..100 {
        ThreadBuilder::new()
            .forum(&forum)
            .slug(thread_slug(now, "Belegt", attempt))
            .create(&db)
            .await;
    }

    let result = create(&forum, "Belegt", &db).await;

    assert!(matches!(result, Err(CoreError::General(_))), "{result:?}");
    assert_eq!(100, thread_count(&db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn creating_an_existing_tag_returns_it(db: PgPool) {
    let existing = TagBuilder::new().tag_name("CSS").slug("css").create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let tag = tags::create("css", "css", None, &mut conn).await.unwrap();

    assert_eq!(existing.tag_id, tag.tag_id);
}
