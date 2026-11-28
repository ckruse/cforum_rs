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

use cf_domains::accounts::{self, CleanTokensJob};
use cf_fixtures::UserBuilder;
use cf_jobs::WorkerJob;
use jiff::{SignedDuration, Timestamp};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

async fn mark_replaced(token: &str, seconds_ago: i64, db: &PgPool) {
    sqlx::query("UPDATE remember_tokens SET replaced_at = NOW() - make_interval(secs => $2) WHERE token_hash = $1")
        .bind(accounts::hash_token(token))
        .bind(seconds_ago as f64)
        .execute(db)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn removes_expired_and_outdated_replaced_tokens(db: PgPool) {
    let user = UserBuilder::new().create(&db).await;
    let expired_at = Timestamp::now() - SignedDuration::from_secs(1);

    let valid = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    accounts::create_auth_token(user.user_id, expired_at, &db)
        .await
        .unwrap();
    let replaced_long_ago = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();
    let replaced_recently = accounts::create_auth_token(user.user_id, super::in_one_day(), &db)
        .await
        .unwrap();

    mark_replaced(&replaced_long_ago, 61, &db).await;
    mark_replaced(&replaced_recently, 30, &db).await;

    CleanTokensJob
        .execute(cf_fixtures::app_state(db.clone()).await, &cf_fixtures::job_model::<CleanTokensJob>())
        .await
        .expect("job should succeed");

    let mut remaining: Vec<String> = sqlx::query_scalar("SELECT token_hash FROM remember_tokens")
        .fetch_all(&db)
        .await
        .unwrap();
    remaining.sort();

    let mut expected = vec![accounts::hash_token(&valid), accounts::hash_token(&replaced_recently)];
    expected.sort();

    assert_eq!(expected, remaining);
}
