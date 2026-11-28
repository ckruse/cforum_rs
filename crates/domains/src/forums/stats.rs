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
use jiff_sqlx::DateTime;
use sqlx::{PgConnection, PgExecutor};

use crate::profiles::{MonthCount, TagCount};

#[derive(Debug, Clone)]
pub struct MonthTotals {
    pub year: i32,
    pub month: i32,
    pub threads: i64,
    pub messages: i64,
}

#[derive(Debug, Clone)]
pub struct UserCount {
    pub user_id: i64,
    pub username: String,
    pub count: i64,
}

#[derive(Debug, Clone)]
pub struct Period {
    pub messages: i64,
    pub threads: i64,
    pub authors: i64,
    pub tags: Vec<TagCount>,
    pub users: Vec<UserCount>,
}

pub async fn monthly_totals(forum_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Vec<MonthTotals>, CoreError> {
    sqlx::query_as!(
        MonthTotals,
        r#"
        SELECT
            EXTRACT(YEAR FROM month)::int AS "year!",
            EXTRACT(MONTH FROM month)::int AS "month!",
            threads AS "threads!",
            messages AS "messages!"
        FROM (
            SELECT date_trunc('month', moment) AS month, SUM(threads)::bigint AS threads, SUM(messages)::bigint AS messages
            FROM forum_stats
            WHERE forum_id = ANY($1::int8[]) AND moment < date_trunc('month', now() AT TIME ZONE 'Europe/Berlin')
            GROUP BY 1
        ) months
        ORDER BY month
        "#,
        forum_ids
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn monthly_authors(
    forum_ids: &[i64],
    from: DateTime,
    to: DateTime,
    db: impl PgExecutor<'_>,
) -> Result<Vec<MonthCount>, CoreError> {
    sqlx::query_as!(
        MonthCount,
        r#"
        SELECT EXTRACT(YEAR FROM month)::int AS "year!", EXTRACT(MONTH FROM month)::int AS "month!", count AS "count!"
        FROM (
            SELECT date_trunc('month', m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin') AS month, COUNT(DISTINCT m.author) AS count
            FROM messages m
            WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
            GROUP BY 1
        ) months
        ORDER BY month
        "#,
        forum_ids,
        from as DateTime,
        to as DateTime
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn oldest_forum_created(forum_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Option<DateTime>, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT MIN(created_at) AS "created_at: DateTime" FROM forums WHERE forum_id = ANY($1)"#,
        forum_ids
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn period(
    forum_ids: &[i64],
    from: DateTime,
    to: DateTime,
    db: &mut PgConnection,
) -> Result<Period, CoreError> {
    let totals = sqlx::query!(
        r#"
        SELECT COUNT(*) AS "messages!", COUNT(DISTINCT m.thread_id) AS "threads!", COUNT(DISTINCT m.author) AS "authors!"
        FROM messages m
        WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
        "#,
        forum_ids,
        from as DateTime,
        to as DateTime
    )
    .fetch_one(&mut *db)
    .await?;

    let tags = sqlx::query_as!(
        TagCount,
        r#"
        SELECT t.slug, t.tag_name, COUNT(*) AS "count!"
        FROM messages m
        JOIN messages_tags mt USING (message_id)
        JOIN tags t USING (tag_id)
        WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
        GROUP BY t.tag_id
        ORDER BY 3 DESC, t.tag_name
        LIMIT 5
        "#,
        forum_ids,
        from as DateTime,
        to as DateTime
    )
    .fetch_all(&mut *db)
    .await?;

    let users = sqlx::query_as!(
        UserCount,
        r#"
        SELECT u.user_id, u.username, COUNT(*) AS "count!"
        FROM messages m
        JOIN users u ON u.user_id = m.user_id
        WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
        GROUP BY u.user_id
        ORDER BY 3 DESC, u.username
        LIMIT 5
        "#,
        forum_ids,
        from as DateTime,
        to as DateTime
    )
    .fetch_all(&mut *db)
    .await?;

    Ok(Period {
        messages: totals.messages,
        threads: totals.threads,
        authors: totals.authors,
        tags,
        users,
    })
}
