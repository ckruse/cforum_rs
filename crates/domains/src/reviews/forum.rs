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

use std::collections::HashMap;

use cf_core::CoreError;
use cf_query_builder as sql;
use jiff::civil::Date;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use url::Url;

use super::code::CodeStats;
use super::user::median;
use super::{code_blocks, year_bounds};
use crate::messages::{Message, MessageWithThread, attach_tags, with_threads};
use crate::profiles::{MonthCount, TagCount};

const TOP_TAGS: usize = 5;
const RISING_TAGS: usize = 3;
const BEST_MESSAGES: i64 = 5;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub messages: i64,
    pub threads: i64,
    pub authors: i64,
    pub registrations: i64,
    pub christmas_eve: i64,
    pub new_years_eve: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagRise {
    pub slug: String,
    pub tag_name: String,
    pub count: i64,
    pub previous: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForumReviewData {
    pub year: i16,
    pub totals: Totals,
    pub previous: Totals,
    pub months: Vec<MonthCount>,
    pub tags: Vec<TagCount>,
    pub rising: Vec<TagRise>,
    pub best_ids: Vec<i64>,
    pub longest_thread: Option<(i64, i64)>,
    pub busiest_day: Option<(Date, i64)>,
    pub median_first_answer: Option<i64>,
    pub unanswered: i64,
    pub first_id: Option<i64>,
    pub last_id: Option<i64>,
    pub code: CodeStats,
}

#[derive(Debug, Clone)]
pub struct ForumReview {
    pub year: i16,
    pub totals: Totals,
    pub previous: Totals,
    pub months: Vec<MonthCount>,
    pub tags: Vec<TagCount>,
    pub rising: Vec<TagRise>,
    pub best: Vec<MessageWithThread>,
    pub longest_thread: Option<(i64, MessageWithThread)>,
    pub busiest_day: Option<(Date, i64)>,
    pub median_first_answer: Option<i64>,
    pub unanswered: i64,
    pub first: Option<MessageWithThread>,
    pub last: Option<MessageWithThread>,
    pub code: CodeStats,
}

pub async fn compute(
    year: i16,
    forum_ids: &[i64],
    base: &Url,
    db: &mut PgConnection,
) -> Result<Option<ForumReviewData>, CoreError> {
    let (Some(bounds), Some(previous_bounds)) = (year_bounds(year), year_bounds(year - 1)) else {
        return Ok(None);
    };

    let current = totals(forum_ids, bounds, db).await?;

    if current.messages == 0 {
        return Ok(None);
    }

    let previous = totals(forum_ids, previous_bounds, db).await?;
    let months = months(forum_ids, bounds, db).await?;
    let (tags, rising) = tags(forum_ids, bounds, previous_bounds.0, db).await?;
    let best_ids = best_ids(forum_ids, bounds, db).await?;
    let longest_thread = longest_thread(forum_ids, bounds, db).await?;
    let busiest_day = busiest_day(forum_ids, bounds, db).await?;
    let (median_first_answer, unanswered) = first_answers(forum_ids, bounds, db).await?;
    let (first_id, last_id) = first_and_last(forum_ids, bounds, db).await?;
    let code = code(forum_ids, bounds, base, db).await?;

    Ok(Some(ForumReviewData {
        year,
        totals: current,
        previous,
        months,
        tags,
        rising,
        best_ids,
        longest_thread,
        busiest_day,
        median_first_answer,
        unanswered,
        first_id,
        last_id,
        code,
    }))
}

pub async fn with_messages(
    data: ForumReviewData,
    forum_ids: &[i64],
    db: &mut PgConnection,
) -> Result<ForumReview, CoreError> {
    let ids = data
        .best_ids
        .iter()
        .copied()
        .chain(data.longest_thread.map(|(_, id)| id))
        .chain(data.first_id)
        .chain(data.last_id)
        .collect::<Vec<_>>();
    let messages = load_messages(ids, forum_ids, db).await?;
    let message = |id: i64| messages.get(&id).cloned();

    Ok(ForumReview {
        year: data.year,
        totals: data.totals,
        previous: data.previous,
        months: data.months,
        tags: data.tags,
        rising: data.rising,
        best: data.best_ids.into_iter().filter_map(message).collect(),
        longest_thread: data
            .longest_thread
            .and_then(|(count, id)| message(id).map(|m| (count, m))),
        busiest_day: data.busiest_day,
        median_first_answer: data.median_first_answer,
        unanswered: data.unanswered,
        first: data.first_id.and_then(message),
        last: data.last_id.and_then(message),
        code: data.code,
    })
}

async fn totals(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Totals, CoreError> {
    let row = sqlx::query!(
        r#"
        SELECT
            COUNT(*) AS "messages!",
            COUNT(*) FILTER (WHERE m.parent_id IS NULL) AS "threads!",
            COUNT(DISTINCT m.author) AS "authors!",
            COUNT(*) FILTER (WHERE to_char(m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin', 'MM-DD') = '12-24') AS "christmas_eve!",
            COUNT(*) FILTER (WHERE to_char(m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin', 'MM-DD') = '12-31') AS "new_years_eve!",
            (SELECT COUNT(*) FROM users u WHERE u.confirmed_at IS NOT NULL AND u.created_at >= $2 AND u.created_at < $3) AS "registrations!"
        FROM messages m
        WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_one(&mut *db)
    .await?;

    Ok(Totals {
        messages: row.messages,
        threads: row.threads,
        authors: row.authors,
        registrations: row.registrations,
        christmas_eve: row.christmas_eve,
        new_years_eve: row.new_years_eve,
    })
}

async fn months(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Vec<MonthCount>, CoreError> {
    sqlx::query_as!(
        MonthCount,
        r#"
        SELECT EXTRACT(YEAR FROM month)::int AS "year!", EXTRACT(MONTH FROM month)::int AS "month!", count AS "count!"
        FROM (
            SELECT date_trunc('month', m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin') AS month, COUNT(*) AS count
            FROM messages m
            WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
            GROUP BY 1
        ) months
        ORDER BY month
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_all(&mut *db)
    .await
    .map_err(CoreError::from)
}

async fn tags(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    previous_from: DateTime,
    db: &mut PgConnection,
) -> Result<(Vec<TagCount>, Vec<TagRise>), CoreError> {
    let rows = sqlx::query_as!(
        TagRise,
        r#"
        WITH current_tags AS (
            SELECT mt.tag_id, COUNT(*) AS n
            FROM messages m
            JOIN messages_tags mt USING (message_id)
            WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
            GROUP BY mt.tag_id
        ),
        previous_tags AS (
            SELECT mt.tag_id, COUNT(*) AS n
            FROM messages m
            JOIN messages_tags mt USING (message_id)
            WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $4 AND m.created_at < $2
            GROUP BY mt.tag_id
        )
        SELECT t.slug, t.tag_name, c.n AS "count!", COALESCE(p.n, 0) AS "previous!"
        FROM current_tags c
        JOIN tags t USING (tag_id)
        LEFT JOIN previous_tags p USING (tag_id)
        ORDER BY c.n DESC, t.tag_name
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime,
        previous_from as DateTime
    )
    .fetch_all(&mut *db)
    .await?;

    let top = rows
        .iter()
        .take(TOP_TAGS)
        .map(|tag| TagCount {
            slug: tag.slug.clone(),
            tag_name: tag.tag_name.clone(),
            count: tag.count,
        })
        .collect();

    let mut rising = rows
        .into_iter()
        .filter(|tag| tag.count > tag.previous)
        .collect::<Vec<_>>();
    rising.sort_by(|a, b| {
        (b.count - b.previous)
            .cmp(&(a.count - a.previous))
            .then_with(|| a.tag_name.cmp(&b.tag_name))
    });
    rising.truncate(RISING_TAGS);

    Ok((top, rising))
}

async fn best_ids(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT m.message_id
        FROM messages m
        WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3 AND m.upvotes > 0
        ORDER BY m.upvotes - m.downvotes DESC, m.created_at DESC, m.message_id DESC
        LIMIT $4
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime,
        BEST_MESSAGES
    )
    .fetch_all(&mut *db)
    .await
    .map_err(CoreError::from)
}

async fn longest_thread(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Option<(i64, i64)>, CoreError> {
    let row = sqlx::query!(
        r#"
        SELECT r.message_id, COUNT(*) AS "count!"
        FROM messages r
        JOIN messages m ON m.thread_id = r.thread_id AND NOT m.deleted AND NOT m.draft
        WHERE r.parent_id IS NULL AND r.forum_id = ANY($1) AND NOT r.deleted AND NOT r.draft AND r.created_at >= $2 AND r.created_at < $3
        GROUP BY r.message_id
        ORDER BY 2 DESC, r.message_id
        LIMIT 1
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_optional(&mut *db)
    .await?;

    Ok(row.map(|row| (row.count, row.message_id)))
}

async fn busiest_day(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Option<(Date, i64)>, CoreError> {
    let row = sqlx::query!(
        r#"
        SELECT (m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin')::date AS "day!", COUNT(*) AS "count!"
        FROM messages m
        WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
        GROUP BY 1
        ORDER BY 2 DESC, 1
        LIMIT 1
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_optional(&mut *db)
    .await?;

    Ok(row.map(|row| (row.day.to_jiff(), row.count)))
}

async fn first_answers(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<(Option<i64>, i64), CoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT
            EXTRACT(EPOCH FROM MIN(a.created_at) - r.created_at)::bigint AS seconds,
            CASE WHEN r.flags ? 'no-answer-admin' THEN r.flags->>'no-answer-admin' = 'yes'
                 ELSE COALESCE(r.flags->>'no-answer' = 'yes', false) END AS "no_answer!"
        FROM messages r
        LEFT JOIN messages a ON a.thread_id = r.thread_id AND a.parent_id IS NOT NULL AND NOT a.deleted AND NOT a.draft
        WHERE r.parent_id IS NULL AND r.forum_id = ANY($1) AND NOT r.deleted AND NOT r.draft AND r.created_at >= $2 AND r.created_at < $3
        GROUP BY r.message_id
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_all(&mut *db)
    .await?;

    let unanswered = rows
        .iter()
        .filter(|row| row.seconds.is_none() && !row.no_answer)
        .count();
    let seconds = rows.into_iter().filter_map(|row| row.seconds).collect();

    Ok((median(seconds), i64::try_from(unanswered).unwrap_or(i64::MAX)))
}

async fn first_and_last(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<(Option<i64>, Option<i64>), CoreError> {
    let row = sqlx::query!(
        r#"
        SELECT
            (SELECT m.message_id FROM messages m
              WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
              ORDER BY m.created_at, m.message_id LIMIT 1) AS first,
            (SELECT m.message_id FROM messages m
              WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
              ORDER BY m.created_at DESC, m.message_id DESC LIMIT 1) AS last
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_one(&mut *db)
    .await?;

    Ok((row.first, row.last))
}

async fn code(
    forum_ids: &[i64],
    (from, until): (DateTime, DateTime),
    base: &Url,
    db: &mut PgConnection,
) -> Result<CodeStats, CoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT m.content, m.format
        FROM messages m
        WHERE m.forum_id = ANY($1) AND NOT m.deleted AND NOT m.draft AND m.created_at >= $2 AND m.created_at < $3
          AND ((m.format = 'cforum' AND m.content LIKE '%[code%')
               OR (m.format IN ('markdown', 'markdown-blog') AND (m.content LIKE '%```%' OR m.content LIKE '%~~~%')))
        "#,
        forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_all(&mut *db)
    .await?;

    let mut stats = CodeStats::default();

    for row in rows {
        stats.add(&code_blocks(&row.content, &row.format, base));
    }

    Ok(stats)
}

async fn load_messages(
    ids: Vec<i64>,
    forum_ids: &[i64],
    db: &mut PgConnection,
) -> Result<HashMap<i64, MessageWithThread>, CoreError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let mut messages: Vec<Message> = sql::select()
        .from("messages m")
        .select("m.*")
        .and_where_with_args("m.message_id = ANY($n)", vec![ids])?
        .and_where_with_args("m.forum_id = ANY($n)", vec![forum_ids.to_vec()])?
        .and_where("NOT m.deleted AND NOT m.draft")
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    attach_tags(&mut messages, db).await?;

    Ok(with_threads(messages, db)
        .await?
        .into_iter()
        .map(|entry| (entry.message.message_id, entry))
        .collect())
}
