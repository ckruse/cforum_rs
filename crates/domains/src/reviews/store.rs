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

use cf_core::{CoreError, time};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::PgConnection;
use url::Url;

use super::forum::{self, ForumReview, ForumReviewData};
use super::user::{self, ReviewScope, UserReview, UserReviewData};
use super::{first_year, latest_year, public_forum_ids};
use crate::AppState;
use crate::effects::Effects;
use crate::page_cache::Site;
use crate::visibility::Visibility;

pub const VERSION: i32 = 1;

pub async fn forum_review(state: &AppState, year: i16) -> Result<Option<ForumReview>, CoreError> {
    let forum_ids = public_forum_ids(state);
    let mut conn = state.pool.acquire().await?;

    let data = match stored_forum_data(year, &mut conn).await? {
        Some(data) => Some(data),
        None => refresh_forum(year, &forum_ids, &state.config.base_url, &mut conn).await?,
    };

    match data {
        Some(data) => Ok(Some(forum::with_messages(data, &forum_ids, &mut conn).await?)),
        None => Ok(None),
    }
}

pub async fn user_review(
    user_id: i64,
    year: i16,
    vis: &Visibility,
    own: bool,
    base: &Url,
    db: &mut PgConnection,
) -> Result<Option<UserReview>, CoreError> {
    let scope = ReviewScope::new(vis, own);

    let data = match stored_user_data(user_id, year, &scope, db).await? {
        Some(data) => Some(data),
        None => refresh_user(user_id, year, &scope, base, db).await?,
    };

    match data {
        Some(data) => Ok(Some(user::with_messages(data, user_id, vis, db).await?)),
        None => Ok(None),
    }
}

pub async fn refresh_stale(state: &AppState) -> Result<(), CoreError> {
    let forum_ids = public_forum_ids(state);
    let base = &state.config.base_url;
    let mut conn = state.pool.acquire().await?;

    let mut years = sqlx::query_scalar!(
        "UPDATE forum_reviews SET stale = false WHERE stale OR version <> $1 RETURNING year",
        VERSION
    )
    .fetch_all(&mut *conn)
    .await?;

    years.extend(missing_forum_years(state, &mut conn).await?);

    let mut effects = Effects::new();

    for year in years {
        match refresh_forum(year, &forum_ids, base, &mut conn).await {
            Ok(_) => effects = effects.page(Site::Forum, format!("/review/{year}")),
            Err(error) => tracing::warn!(year, %error, "refreshing forum review failed"),
        }
    }

    effects.apply(state).await;

    sqlx::query!("DELETE FROM user_reviews WHERE version <> $1", VERSION)
        .execute(&mut *conn)
        .await?;

    let rows = sqlx::query!(
        r#"UPDATE user_reviews SET stale = false WHERE stale RETURNING user_id, year, scope AS "scope: sqlx::types::Json<ReviewScope>""#
    )
    .fetch_all(&mut *conn)
    .await?;

    for row in rows {
        if let Err(error) = refresh_user(row.user_id, row.year, &row.scope, base, &mut conn).await {
            tracing::warn!(user_id = row.user_id, year = row.year, %error, "refreshing user review failed");
        }
    }

    Ok(())
}

pub async fn mark_stale(year: Option<i16>, user_id: Option<i64>, db: &mut PgConnection) -> Result<(), CoreError> {
    if user_id.is_none() {
        sqlx::query!("UPDATE forum_reviews SET stale = true WHERE $1::smallint IS NULL OR year = $1", year)
            .execute(&mut *db)
            .await?;
    }

    sqlx::query!(
        r#"UPDATE user_reviews SET stale = true
           WHERE ($1::smallint IS NULL OR year = $1) AND ($2::bigint IS NULL OR user_id = $2)"#,
        year,
        user_id
    )
    .execute(&mut *db)
    .await?;

    Ok(())
}

async fn missing_forum_years(state: &AppState, db: &mut PgConnection) -> Result<Vec<i16>, CoreError> {
    let Some(first) = first_year(state).await? else {
        return Ok(Vec::new());
    };

    let stored = sqlx::query_scalar!("SELECT year FROM forum_reviews")
        .fetch_all(db)
        .await?;

    let latest = latest_year(time::today());

    Ok((first..=latest).filter(|year| !stored.contains(year)).collect())
}

async fn stored_forum_data(year: i16, db: &mut PgConnection) -> Result<Option<ForumReviewData>, CoreError> {
    let row = sqlx::query!("SELECT version, data FROM forum_reviews WHERE year = $1", year)
        .fetch_optional(db)
        .await?;

    Ok(row.and_then(|row| decode(row.version, row.data)))
}

async fn stored_user_data(
    user_id: i64,
    year: i16,
    scope: &ReviewScope,
    db: &mut PgConnection,
) -> Result<Option<UserReviewData>, CoreError> {
    let row = sqlx::query!(
        "SELECT version, data FROM user_reviews WHERE user_id = $1 AND year = $2 AND scope = $3",
        user_id,
        year,
        encode(scope)?
    )
    .fetch_optional(db)
    .await?;

    Ok(row.and_then(|row| decode(row.version, row.data)))
}

async fn refresh_forum(
    year: i16,
    forum_ids: &[i64],
    base: &Url,
    db: &mut PgConnection,
) -> Result<Option<ForumReviewData>, CoreError> {
    let Some(data) = forum::compute(year, forum_ids, base, db).await? else {
        return Ok(None);
    };

    sqlx::query!(
        r#"INSERT INTO forum_reviews (year, version, data, computed_at)
           VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc')
           ON CONFLICT (year) DO UPDATE
             SET version = EXCLUDED.version, data = EXCLUDED.data, computed_at = EXCLUDED.computed_at"#,
        year,
        VERSION,
        encode(&data)?
    )
    .execute(db)
    .await?;

    Ok(Some(data))
}

async fn refresh_user(
    user_id: i64,
    year: i16,
    scope: &ReviewScope,
    base: &Url,
    db: &mut PgConnection,
) -> Result<Option<UserReviewData>, CoreError> {
    let Some(data) = user::compute(user_id, year, scope, base, db).await? else {
        sqlx::query!(
            "DELETE FROM user_reviews WHERE user_id = $1 AND year = $2 AND scope = $3",
            user_id,
            year,
            encode(scope)?
        )
        .execute(db)
        .await?;

        return Ok(None);
    };

    sqlx::query!(
        r#"INSERT INTO user_reviews (user_id, year, scope, version, data, computed_at)
           VALUES ($1, $2, $3, $4, $5, NOW() AT TIME ZONE 'utc')
           ON CONFLICT (user_id, year, scope) DO UPDATE
             SET version = EXCLUDED.version, data = EXCLUDED.data, computed_at = EXCLUDED.computed_at"#,
        user_id,
        year,
        encode(scope)?,
        VERSION,
        encode(&data)?
    )
    .execute(db)
    .await?;

    Ok(Some(data))
}

fn encode(value: &impl Serialize) -> Result<serde_json::Value, CoreError> {
    serde_json::to_value(value).map_err(|error| CoreError::General(error.to_string()))
}

fn decode<T: DeserializeOwned>(version: i32, data: serde_json::Value) -> Option<T> {
    if version != VERSION {
        return None;
    }

    serde_json::from_value(data).ok()
}
