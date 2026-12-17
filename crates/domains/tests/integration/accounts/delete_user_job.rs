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

use cf_domains::accounts::{self, DeleteUserJob};
use cf_domains::auditing::Act;
use cf_domains::effects::Effects;
use cf_domains::live::Affected;
use cf_domains::page_cache::{CacheKey, CachePolicy, Site};
use cf_domains::search::IndexMessageJob;
use cf_fixtures::{MessageBuilder, UserBuilder};
use cf_jobs::{Job, WorkerJob};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::queued_deletions;
use crate::support::queued_message_ids;

async fn user_exists(user_id: i64, db: &PgPool) -> bool {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE user_id = $1)")
        .bind(user_id)
        .fetch_one(db)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn deletes_marked_user_and_invalidates_cache(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let message = MessageBuilder::new().user_id(user.user_id).create(&db).await;
    let state = cf_fixtures::app_state(db.clone()).await;
    let page = CacheKey::new(Site::Forum, "/", "_").unwrap();

    state
        .page_cache
        .store(&page, "text/html", b"page".to_vec(), CachePolicy::default(), state.page_cache.generation())
        .await;

    assert!(state.session_user(user.user_id).await.is_some());

    let mut conn = db.acquire().await.unwrap();
    let effects = accounts::delete_user(user.user_id, Act::Destroy, None, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, Effects::new().access_changed(Affected::Users(vec![user.user_id])));

    DeleteUserJob { user_id: user.user_id }
        .execute(state.clone(), &cf_fixtures::job_model::<DeleteUserJob>())
        .await
        .expect("job should succeed");

    assert!(!user_exists(user.user_id, &db).await);
    assert!(state.session_user(user.user_id).await.is_none());
    assert!(state.page_cache.get(&page).await.is_none());
    assert_eq!(vec![message.message_id], queued_message_ids(IndexMessageJob::NAME, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn keeps_user_not_marked_for_deletion(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;

    DeleteUserJob { user_id: user.user_id }
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<DeleteUserJob>())
        .await
        .expect("job should succeed");

    assert!(user_exists(user.user_id, &db).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_user_skips_user_already_in_deletion(db: PgPool) {
    let user = UserBuilder::new().in_deletion(true).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let effects = accounts::delete_user(user.user_id, Act::Destroy, None, &mut conn)
        .await
        .unwrap();

    let jobs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE job_name = $1")
        .bind(DeleteUserJob::NAME)
        .fetch_one(&db)
        .await
        .unwrap();

    assert_eq!(effects, Effects::new());
    assert_eq!(0, jobs);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn protected_user_is_never_deleted(db: PgPool) {
    let user = UserBuilder::new().protected(true).create(&db).await;
    let marked = UserBuilder::new().protected(true).in_deletion(true).create(&db).await;

    let mut conn = db.acquire().await.unwrap();
    let effects = accounts::delete_user(user.user_id, Act::Destroy, None, &mut conn)
        .await
        .unwrap();

    assert_eq!(effects, Effects::new());
    assert!(queued_deletions(&db).await.is_empty());

    DeleteUserJob {
        user_id: marked.user_id,
    }
    .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<DeleteUserJob>())
    .await
    .expect("job should succeed");

    assert!(user_exists(marked.user_id, &db).await);
}
