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
use cf_query_builder::{self as sql, SelectStatement};
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};

use crate::accounts::{Author, HasAvatar, User};
use crate::badges::BadgeMedalType;
use crate::messages::{Message, MessagePage, MessageWithThread, load_with_threads, with_threads, with_user_flags};
use crate::pagination::{checked_offset, checked_page_count, page_count};
use crate::visibility::Visibility;

pub const PUBLIC_AFTER_DAYS: i64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    #[default]
    Username,
    Score,
    Activity,
    CreatedAt,
}

impl Column {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Score => "score",
            Self::Activity => "activity",
            Self::CreatedAt => "created_at",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NameMatch {
    #[default]
    Contains,
    Prefix,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ListedUser {
    pub user_id: i64,
    pub username: String,
    pub score: i32,
    pub activity: i32,
    pub created_at: DateTime,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
}

impl HasAvatar for ListedUser {
    fn user_id(&self) -> i64 {
        self.user_id
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}

#[derive(Debug, Clone)]
pub struct UserPage {
    pub users: Vec<ListedUser>,
    pub total: i64,
    pub pages: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize, Deserialize)]
pub struct TagCount {
    pub slug: String,
    pub tag_name: String,
    pub count: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize, Deserialize)]
pub struct MonthCount {
    pub year: i32,
    pub month: i32,
    pub count: i64,
}

#[derive(Debug, Clone)]
pub struct ScoreEntry {
    pub value: Option<i32>,
    pub message: Option<MessageWithThread>,
}

#[derive(Debug, Clone)]
pub struct ScorePage {
    pub entries: Vec<ScoreEntry>,
    pub total: i64,
    pub pages: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserBadge {
    pub name: String,
    pub slug: String,
    pub badge_medal_type: BadgeMedalType,
    pub times: i64,
    pub created_at: DateTime,
}

fn listed_users_query(term: Option<&str>) -> Result<SelectStatement, CoreError> {
    let query = sql::select()
        .from("users")
        .and_where("active AND NOT in_deletion")
        .and_where("confirmed_at IS NOT NULL");

    let Some(term) = term else {
        return Ok(query);
    };

    Ok(query.and_where_with_args("LOWER(username) LIKE LOWER($n) ESCAPE '\\'", vec![contains_pattern(term)])?)
}

fn contains_pattern(term: &str) -> String {
    format!("%{}%", sql::escape_like(term))
}

fn prefix_pattern(term: &str) -> String {
    format!("{}%", sql::escape_like(term))
}

pub async fn suggest_users(
    term: &str,
    matching: NameMatch,
    except: Option<i64>,
    limit: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<Author>, CoreError> {
    let pattern = match matching {
        NameMatch::Contains => contains_pattern(term),
        NameMatch::Prefix => prefix_pattern(term),
    };

    sqlx::query_as!(
        Author,
        r#"
        SELECT user_id, username, admin, active, score, avatar_file_name, avatar_updated_at
        FROM users
        WHERE
            active
            AND NOT in_deletion
            AND LOWER(username) LIKE LOWER($1) ESCAPE '\'
            AND user_id IS DISTINCT FROM $2
        ORDER BY activity DESC, username
        LIMIT $3
        "#,
        pattern,
        except,
        limit
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn list_users(
    term: Option<&str>,
    column: Column,
    descending: bool,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<UserPage>, CoreError> {
    let total: i64 = listed_users_query(term)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let direction = if descending {
        "DESC NULLS LAST"
    } else {
        "ASC NULLS FIRST"
    };

    let users = listed_users_query(term)?
        .select("user_id, username, score, activity, created_at, avatar_file_name, avatar_updated_at")
        .order_by(sql::assert_sql_safe(format!("{} {direction}", column.as_str())))
        .order_by("created_at DESC")
        .order_by("user_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(UserPage { users, total, pages }))
}

pub async fn get_profile_user(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(User, "SELECT * FROM users WHERE user_id = $1", user_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn personal_data_public(user_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(
             SELECT 1
               FROM messages
              WHERE user_id = $1
                AND NOT deleted
                AND NOT draft
                AND created_at <= (now() AT TIME ZONE 'UTC') - ($2::bigint * interval '1 day')
           ) AS "public!""#,
        user_id,
        PUBLIC_AFTER_DAYS
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn count_messages(
    user_id: i64,
    vis: &Visibility,
    bounds: Option<(DateTime, DateTime)>,
    db: impl PgExecutor<'_>,
) -> Result<i64, CoreError> {
    authored_base(user_id, vis, bounds)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

pub async fn tag_counts(
    user_id: i64,
    vis: &Visibility,
    bounds: Option<(DateTime, DateTime)>,
    limit: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<TagCount>, CoreError> {
    authored_base(user_id, vis, bounds)?
        .inner_join("messages_tags mt", "mt.message_id = m.message_id")
        .inner_join("tags t", "t.tag_id = mt.tag_id")
        .select("t.slug")
        .select("t.tag_name")
        .select("COUNT(*) AS count")
        .group_by("t.slug")
        .group_by("t.tag_name")
        .order_by("COUNT(*) DESC")
        .order_by("t.tag_name")
        .limit(limit)
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn messages_per_month(
    user_id: i64,
    vis: &Visibility,
    db: impl PgExecutor<'_>,
) -> Result<Vec<MonthCount>, CoreError> {
    let months = authored_base(user_id, vis, None)?
        .select("date_trunc('month', m.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin') AS m_month")
        .select("COUNT(*) AS count")
        .group_by("1");

    sql::select()
        .with_cte("months", months)?
        .select("EXTRACT(YEAR FROM m_month)::int AS year")
        .select("EXTRACT(MONTH FROM m_month)::int AS month")
        .select("count")
        .from("months")
        .order_by("m_month")
        .into_query_as()
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub(crate) fn authored_base(
    user_id: i64,
    vis: &Visibility,
    bounds: Option<(DateTime, DateTime)>,
) -> Result<SelectStatement, CoreError> {
    let mut query = sql::select()
        .from("messages m")
        .and_where_with_args("m.user_id = $n", vec![user_id])?
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    if let Some((from, until)) = bounds {
        query = query
            .and_where_with_args("m.created_at >= $n", vec![from])?
            .and_where_with_args("m.created_at < $n", vec![until])?;
    }

    vis.restrict_messages(query, "m")
}

pub(crate) fn authored_query(
    user_id: i64,
    vis: &Visibility,
    bounds: Option<(DateTime, DateTime)>,
) -> Result<SelectStatement, CoreError> {
    with_user_flags(authored_base(user_id, vis, bounds)?.select("m.*"), vis.user_id)
}

pub async fn list_messages(
    user_id: i64,
    vis: &Visibility,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<MessagePage>, CoreError> {
    let total = count_messages(user_id, vis, None, &mut *db).await?;
    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let messages: Vec<Message> = authored_query(user_id, vis, None)?
        .order_by("m.created_at DESC")
        .order_by("m.message_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    let messages = with_threads(messages, db).await?;

    Ok(Some(MessagePage { messages, total, pages }))
}

pub async fn best_scored_messages(
    user_id: i64,
    vis: &Visibility,
    bounds: Option<(DateTime, DateTime)>,
    limit: i64,
    db: &mut PgConnection,
) -> Result<Vec<MessageWithThread>, CoreError> {
    let messages: Vec<Message> = authored_query(user_id, vis, bounds)?
        .and_where("m.upvotes > 0")
        .order_by("m.upvotes - m.downvotes DESC")
        .order_by("m.created_at DESC")
        .order_by("m.message_id DESC")
        .limit(limit)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    with_threads(messages, db).await
}

pub async fn received_scores(
    user_id: i64,
    vis: &Visibility,
    own: bool,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<ScorePage>, CoreError> {
    let Some(offset) = checked_offset(page, per_page) else {
        return Ok(None);
    };

    let rows = sqlx::query!(
        r#"SELECT s.value, COALESCE(m1.message_id, m2.message_id) AS message_id, COUNT(*) OVER () AS "total!"
             FROM scores s
             LEFT JOIN messages m1 ON m1.message_id = s.message_id
             LEFT JOIN votes v ON v.vote_id = s.vote_id
             LEFT JOIN messages m2 ON m2.message_id = v.message_id
            WHERE s.user_id = $1
              AND (m1.message_id IS NULL OR (m1.forum_id = ANY($2) AND (m1.forum_id = ANY($3) OR NOT m1.deleted)))
              AND (m2.message_id IS NULL OR (m2.forum_id = ANY($2) AND (m2.forum_id = ANY($3) OR NOT m2.deleted) AND ($4 OR m2.user_id = $1)))
              AND ($4 OR s.value > 0)
            ORDER BY s.created_at DESC, s.score_id DESC
            LIMIT $5 OFFSET $6"#,
        user_id,
        &vis.forum_ids,
        &vis.view_all_forum_ids,
        own,
        per_page,
        offset
    )
    .fetch_all(&mut *db)
    .await?;

    let total = rows.first().map_or(0, |row| row.total);
    let rows = rows.into_iter().map(|row| (Some(row.value), row.message_id)).collect();

    score_page(rows, total, page, per_page, vis, db).await
}

pub async fn own_votes(
    user_id: i64,
    vis: &Visibility,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<ScorePage>, CoreError> {
    let Some(offset) = checked_offset(page, per_page) else {
        return Ok(None);
    };

    let rows = sqlx::query!(
        r#"SELECT m.message_id, sc.value AS "value?", COUNT(*) OVER () AS "total!"
             FROM votes v
             JOIN messages m ON m.message_id = v.message_id
             LEFT JOIN LATERAL (
               SELECT s.value FROM scores s WHERE s.vote_id = v.vote_id ORDER BY s.score_id LIMIT 1
             ) sc ON true
            WHERE v.user_id = $1
              AND m.forum_id = ANY($2)
              AND (m.forum_id = ANY($3) OR NOT m.deleted)
            ORDER BY m.created_at DESC, v.vote_id DESC
            LIMIT $4 OFFSET $5"#,
        user_id,
        &vis.forum_ids,
        &vis.view_all_forum_ids,
        per_page,
        offset
    )
    .fetch_all(&mut *db)
    .await?;

    let total = rows.first().map_or(0, |row| row.total);
    let rows = rows.into_iter().map(|row| (row.value, Some(row.message_id))).collect();

    score_page(rows, total, page, per_page, vis, db).await
}

async fn score_page(
    rows: Vec<(Option<i32>, Option<i64>)>,
    total: i64,
    page: i64,
    per_page: i64,
    vis: &Visibility,
    db: &mut PgConnection,
) -> Result<Option<ScorePage>, CoreError> {
    if rows.is_empty() && page > 1 {
        return Ok(None);
    }

    let mut message_ids = rows.iter().filter_map(|(_, id)| *id).collect::<Vec<_>>();
    message_ids.sort_unstable();
    message_ids.dedup();

    let messages = load_with_threads(message_ids, vis.user_id, db).await?;

    let entries = rows
        .into_iter()
        .map(|(value, message_id)| ScoreEntry {
            value,
            message: message_id.and_then(|id| messages.get(&id).cloned()),
        })
        .collect();

    Ok(Some(ScorePage {
        entries,
        total,
        pages: page_count(total, per_page),
    }))
}

pub async fn user_badges(user_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<UserBadge>, CoreError> {
    sqlx::query_as!(
        UserBadge,
        r#"SELECT b.name, b.slug, b.badge_medal_type, COUNT(*) AS "times!", MIN(bu.created_at) AS "created_at!"
             FROM badges_users bu
             JOIN badges b USING (badge_id)
            WHERE bu.user_id = $1 AND bu.active
            GROUP BY b.badge_id
            ORDER BY b.badge_medal_type DESC, b.name"#,
        user_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
