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

use std::collections::{BTreeMap, HashMap, HashSet};

use cf_core::{CoreError, time};
use cf_query_builder as sql;
use jiff::civil::Date;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use url::Url;

use super::archetype::{Archetype, Traits, archetype};
use super::code::CodeStats;
use super::{code_blocks, year_bounds};
use crate::accounts::HasAvatar;
use crate::messages::{Message, MessageWithThread, attach_tags, with_threads};
use crate::profiles::{self, MonthCount, TagCount, UserBadge, authored_base, authored_query};
use crate::visibility::{Deleted, Visibility};

const TOP_TAGS: usize = 5;
const NEW_TAGS: usize = 5;
const BEST_MESSAGES: i64 = 3;
const PARTNERS: i64 = 3;
const ALL_TAGS: i64 = 1000;

#[derive(Debug, Clone, sqlx::FromRow)]
struct Row {
    message_id: i64,
    parent_id: Option<i64>,
    created_at: DateTime,
    content: String,
    format: String,
    accepted: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Parent {
    message_id: i64,
    user_id: Option<i64>,
    username: Option<String>,
    avatar_file_name: Option<String>,
    avatar_updated_at: Option<DateTime>,
    created_at: DateTime,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize, Deserialize)]
pub struct Partner {
    pub user_id: i64,
    pub username: String,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
    pub count: i64,
}

impl HasAvatar for Partner {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Streak {
    pub days: i64,
    pub from: Date,
    pub until: Date,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewScope {
    pub forum_ids: Vec<i64>,
    pub view_all_forum_ids: Vec<i64>,
    pub deleted: Deleted,
    pub own: bool,
}

impl ReviewScope {
    pub fn new(vis: &Visibility, own: bool) -> Self {
        let mut forum_ids = vis.forum_ids.clone();
        let mut view_all_forum_ids = vis.view_all_forum_ids.clone();
        forum_ids.sort_unstable();
        forum_ids.dedup();
        view_all_forum_ids.sort_unstable();
        view_all_forum_ids.dedup();

        Self {
            forum_ids,
            view_all_forum_ids,
            deleted: vis.deleted,
            own,
        }
    }

    pub fn visibility(&self, user_id: i64) -> Visibility {
        Visibility {
            forum_ids: self.forum_ids.clone(),
            user_id: if self.own { Some(user_id) } else { None },
            view_all_forum_ids: self.view_all_forum_ids.clone(),
            deleted: self.deleted,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserReviewData {
    pub year: i16,
    pub messages: i64,
    pub threads: i64,
    pub answers: i64,
    pub previous: i64,
    pub months: Vec<MonthCount>,
    pub tags: Vec<TagCount>,
    pub new_tags: Vec<TagCount>,
    pub best_ids: Vec<i64>,
    pub accepted: i64,
    pub points: i64,
    pub badges: Vec<UserBadge>,
    pub mentions: i64,
    pub replied_to: Vec<Partner>,
    pub replied_by: Vec<Partner>,
    pub streak: Option<Streak>,
    pub record_day: Option<(Date, i64)>,
    pub fastest: Option<(i64, i64)>,
    pub longest: Option<(i64, i64)>,
    pub code: CodeStats,
    pub code_messages: i64,
    pub archetype: Archetype,
    pub hours: Option<[i64; 24]>,
    pub percentile: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Records {
    pub streak: Option<Streak>,
    pub record_day: Option<(Date, i64)>,
    pub fastest: Option<(i64, MessageWithThread)>,
    pub longest: Option<(i64, MessageWithThread)>,
}

#[derive(Debug, Clone)]
pub struct UserReview {
    pub year: i16,
    pub messages: i64,
    pub threads: i64,
    pub answers: i64,
    pub previous: i64,
    pub months: Vec<MonthCount>,
    pub tags: Vec<TagCount>,
    pub new_tags: Vec<TagCount>,
    pub best: Vec<MessageWithThread>,
    pub accepted: i64,
    pub points: i64,
    pub badges: Vec<UserBadge>,
    pub mentions: i64,
    pub replied_to: Vec<Partner>,
    pub replied_by: Vec<Partner>,
    pub records: Records,
    pub code: CodeStats,
    pub code_messages: i64,
    pub archetype: Archetype,
    pub hours: Option<[i64; 24]>,
    pub percentile: Option<i64>,
}

pub async fn compute(
    user_id: i64,
    year: i16,
    scope: &ReviewScope,
    base: &Url,
    db: &mut PgConnection,
) -> Result<Option<UserReviewData>, CoreError> {
    let (Some(bounds), Some(previous_bounds)) = (year_bounds(year), year_bounds(year - 1)) else {
        return Ok(None);
    };

    let vis = &scope.visibility(user_id);
    let rows: Vec<Row> = authored_base(user_id, vis, Some(bounds))?
        .select("m.message_id, m.parent_id, m.created_at, m.content, m.format")
        .select("COALESCE(m.flags->>'accepted' = 'yes', false) AS accepted")
        .order_by("m.created_at")
        .order_by("m.message_id")
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    if rows.is_empty() {
        return Ok(None);
    }

    let ids = rows.iter().map(|row| row.message_id).collect::<Vec<_>>();
    let parent_ids = rows.iter().filter_map(|row| row.parent_id).collect::<Vec<_>>();

    let parents = load_parents(parent_ids, vis, db).await?;
    let replied_by = replied_by(user_id, ids, vis, db).await?;
    let previous = profiles::count_messages(user_id, vis, Some(previous_bounds), &mut *db).await?;
    let all_tags = profiles::tag_counts(user_id, vis, Some(bounds), ALL_TAGS, &mut *db).await?;
    let earlier_tags = earlier_tags(user_id, vis, bounds.0, db).await?;
    let best_ids = best_ids(user_id, vis, bounds, db).await?;
    let points = points(user_id, vis, bounds, db).await?;
    let badges = badges(user_id, bounds, db).await?;
    let mentions = mentions(user_id, vis, bounds, db).await?;
    let percentile = if scope.own {
        percentile(user_id, vis, bounds, db).await?
    } else {
        None
    };

    let messages = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    let threads = count(rows.iter().filter(|row| row.parent_id.is_none()));
    let answers = messages - threads;
    let accepted = count(rows.iter().filter(|row| row.accepted));

    let mut code = CodeStats::default();
    let mut code_messages = 0;
    let mut hours = [0_i64; 24];
    let mut months: BTreeMap<i8, i64> = BTreeMap::new();
    let mut days: BTreeMap<Date, i64> = BTreeMap::new();

    for row in &rows {
        let local = time::local(&row.created_at);
        let blocks = code_blocks(&row.content, &row.format, base);

        if !blocks.is_empty() {
            code_messages += 1;
            code.add(&blocks);
        }

        if let Some(slot) = usize::try_from(local.hour()).ok().and_then(|hour| hours.get_mut(hour)) {
            *slot += 1;
        }

        *months.entry(local.month()).or_default() += 1;
        *days.entry(local.date()).or_default() += 1;
    }

    let replies = reply_times(user_id, &rows, &parents);
    let replied_to = replied_to(user_id, &rows, &parents);
    let longest = rows
        .iter()
        .map(|row| (own_text_length(&row.content), row.message_id))
        .max_by(|(a_len, a_id), (b_len, b_id)| a_len.cmp(b_len).then_with(|| b_id.cmp(a_id)));
    let fastest = replies.iter().min_by_key(|(seconds, _)| *seconds).copied();

    let new_tags = if earlier_tags.is_empty() {
        Vec::new()
    } else {
        all_tags
            .iter()
            .filter(|tag| !earlier_tags.contains(&tag.slug))
            .take(NEW_TAGS)
            .cloned()
            .collect::<Vec<_>>()
    };

    let traits = Traits {
        messages,
        threads,
        answers,
        accepted,
        median_reply_seconds: median(replies.iter().map(|(seconds, _)| *seconds).collect()),
        code_messages,
        night_messages: hours
            .iter()
            .enumerate()
            .filter(|(hour, _)| *hour >= 22 || *hour < 4)
            .map(|(_, n)| n)
            .sum(),
        morning_messages: hours
            .iter()
            .enumerate()
            .filter(|(hour, _)| (5..8).contains(hour))
            .map(|(_, n)| n)
            .sum(),
        distinct_tags: i64::try_from(all_tags.len()).unwrap_or(i64::MAX),
    };

    Ok(Some(UserReviewData {
        year,
        messages,
        threads,
        answers,
        previous,
        months: months
            .into_iter()
            .map(|(month, count)| MonthCount {
                year: i32::from(year),
                month: i32::from(month),
                count,
            })
            .collect(),
        tags: all_tags.into_iter().take(TOP_TAGS).collect(),
        new_tags,
        best_ids,
        accepted,
        points,
        badges,
        mentions,
        replied_to,
        replied_by,
        streak: streak(days.keys().copied()),
        record_day: days
            .iter()
            .max_by(|(a_day, a), (b_day, b)| a.cmp(b).then_with(|| b_day.cmp(a_day)))
            .map(|(day, n)| (*day, *n)),
        fastest,
        longest,
        code,
        code_messages,
        archetype: archetype(&traits),
        hours: if scope.own { Some(hours) } else { None },
        percentile,
    }))
}

pub async fn with_messages(
    data: UserReviewData,
    user_id: i64,
    vis: &Visibility,
    db: &mut PgConnection,
) -> Result<UserReview, CoreError> {
    let ids = data
        .best_ids
        .iter()
        .copied()
        .chain(data.fastest.map(|(_, id)| id))
        .chain(data.longest.map(|(_, id)| id))
        .collect::<Vec<_>>();
    let messages = load_messages(user_id, vis, ids, db).await?;
    let message = |id: i64| messages.get(&id).cloned();
    let detail = |entry: Option<(i64, i64)>| entry.and_then(|(value, id)| message(id).map(|m| (value, m)));

    Ok(UserReview {
        year: data.year,
        messages: data.messages,
        threads: data.threads,
        answers: data.answers,
        previous: data.previous,
        months: data.months,
        tags: data.tags,
        new_tags: data.new_tags,
        best: data.best_ids.iter().copied().filter_map(message).collect(),
        accepted: data.accepted,
        points: data.points,
        badges: data.badges,
        mentions: data.mentions,
        replied_to: data.replied_to,
        replied_by: data.replied_by,
        records: Records {
            streak: data.streak,
            record_day: data.record_day,
            fastest: detail(data.fastest),
            longest: detail(data.longest),
        },
        code: data.code,
        code_messages: data.code_messages,
        archetype: data.archetype,
        hours: data.hours,
        percentile: data.percentile,
    })
}

fn count<T>(iter: impl Iterator<Item = T>) -> i64 {
    i64::try_from(iter.count()).unwrap_or(i64::MAX)
}

fn reply_times(user_id: i64, rows: &[Row], parents: &HashMap<i64, Parent>) -> Vec<(i64, i64)> {
    rows.iter()
        .filter_map(|row| {
            let parent = parents.get(&row.parent_id?)?;

            if parent.user_id == Some(user_id) {
                return None;
            }

            let seconds = row
                .created_at
                .to_jiff()
                .duration_since(parent.created_at.to_jiff())
                .as_secs();

            (seconds >= 0).then_some((seconds, row.message_id))
        })
        .collect()
}

fn replied_to(user_id: i64, rows: &[Row], parents: &HashMap<i64, Parent>) -> Vec<Partner> {
    let mut partners: HashMap<i64, Partner> = HashMap::new();

    for parent in rows.iter().filter_map(|row| parents.get(&row.parent_id?)) {
        let (Some(id), Some(username)) = (parent.user_id, parent.username.as_ref()) else {
            continue;
        };

        if id == user_id {
            continue;
        }

        partners
            .entry(id)
            .or_insert_with(|| Partner {
                user_id: id,
                username: username.clone(),
                avatar_file_name: parent.avatar_file_name.clone(),
                avatar_updated_at: parent.avatar_updated_at,
                count: 0,
            })
            .count += 1;
    }

    let mut partners = partners.into_values().collect::<Vec<_>>();
    partners.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.username.cmp(&b.username)));
    partners.truncate(usize::try_from(PARTNERS).unwrap_or_default());
    partners
}

fn own_text_length(content: &str) -> i64 {
    let chars = content
        .lines()
        .filter(|line| !line.trim_start().starts_with('>'))
        .map(|line| line.trim().chars().count())
        .sum::<usize>();

    i64::try_from(chars).unwrap_or(i64::MAX)
}

pub(crate) fn median(mut values: Vec<i64>) -> Option<i64> {
    if values.is_empty() {
        return None;
    }

    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

pub(crate) fn streak(days: impl Iterator<Item = Date>) -> Option<Streak> {
    let mut best: Option<Streak> = None;
    let mut current: Option<Streak> = None;

    for day in days {
        current = match current {
            Some(run) if run.until.tomorrow().ok() == Some(day) => Some(Streak {
                days: run.days + 1,
                until: day,
                ..run
            }),
            _ => Some(Streak {
                days: 1,
                from: day,
                until: day,
            }),
        };

        if let Some(run) = current
            && best.is_none_or(|b| run.days > b.days)
        {
            best = Some(run);
        }
    }

    best
}

async fn load_parents(
    ids: Vec<i64>,
    vis: &Visibility,
    db: &mut PgConnection,
) -> Result<HashMap<i64, Parent>, CoreError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let query = sql::select()
        .from("messages m")
        .left_join("users u", "u.user_id = m.user_id")
        .select("m.message_id, m.user_id, u.username, u.avatar_file_name, u.avatar_updated_at, m.created_at")
        .and_where_with_args("m.message_id = ANY($n)", vec![ids])?
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    let parents: Vec<Parent> = vis
        .restrict_messages(query, "m")?
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(parents.into_iter().map(|parent| (parent.message_id, parent)).collect())
}

async fn replied_by(
    user_id: i64,
    ids: Vec<i64>,
    vis: &Visibility,
    db: &mut PgConnection,
) -> Result<Vec<Partner>, CoreError> {
    let query = sql::select()
        .from("messages m")
        .inner_join("users u", "u.user_id = m.user_id")
        .select("u.user_id, u.username, u.avatar_file_name, u.avatar_updated_at, COUNT(*) AS count")
        .and_where_with_args("m.parent_id = ANY($n)", vec![ids])?
        .and_where_with_args("m.user_id <> $n", vec![user_id])?
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    vis.restrict_messages(query, "m")?
        .group_by("u.user_id")
        .group_by("u.username")
        .group_by("u.avatar_file_name")
        .group_by("u.avatar_updated_at")
        .order_by("COUNT(*) DESC")
        .order_by("u.username")
        .limit(PARTNERS)
        .into_query_as()
        .fetch_all(&mut *db)
        .await
        .map_err(CoreError::from)
}

async fn earlier_tags(
    user_id: i64,
    vis: &Visibility,
    before: DateTime,
    db: &mut PgConnection,
) -> Result<HashSet<String>, CoreError> {
    let slugs: Vec<String> = authored_base(user_id, vis, None)?
        .inner_join("messages_tags mt", "mt.message_id = m.message_id")
        .inner_join("tags t", "t.tag_id = mt.tag_id")
        .select("DISTINCT t.slug")
        .and_where_with_args("m.created_at < $n", vec![before])?
        .into_query_scalar()
        .fetch_all(&mut *db)
        .await?;

    Ok(slugs.into_iter().collect())
}

async fn load_messages(
    user_id: i64,
    vis: &Visibility,
    ids: Vec<i64>,
    db: &mut PgConnection,
) -> Result<HashMap<i64, MessageWithThread>, CoreError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let mut messages: Vec<Message> = authored_query(user_id, vis, None)?
        .and_where_with_args("m.message_id = ANY($n)", vec![ids])?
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

async fn points(
    user_id: i64,
    vis: &Visibility,
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<i64, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT COALESCE(SUM(s.value), 0)::bigint AS "points!"
             FROM scores s
             LEFT JOIN messages m1 ON m1.message_id = s.message_id
             LEFT JOIN votes v ON v.vote_id = s.vote_id
             LEFT JOIN messages m2 ON m2.message_id = v.message_id
            WHERE s.user_id = $1
              AND s.value > 0
              AND COALESCE(m1.created_at, m2.created_at, s.created_at) >= $4
              AND COALESCE(m1.created_at, m2.created_at, s.created_at) < $5
              AND (m1.message_id IS NULL OR (m1.forum_id = ANY($2) AND (m1.forum_id = ANY($3) OR NOT m1.deleted)))
              AND (m2.message_id IS NULL OR (m2.forum_id = ANY($2) AND (m2.forum_id = ANY($3) OR NOT m2.deleted) AND m2.user_id = $1))"#,
        user_id,
        &vis.forum_ids,
        &vis.view_all_forum_ids,
        from as DateTime,
        until as DateTime
    )
    .fetch_one(&mut *db)
    .await
    .map_err(CoreError::from)
}

async fn badges(
    user_id: i64,
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Vec<UserBadge>, CoreError> {
    sqlx::query_as!(
        UserBadge,
        r#"SELECT b.name, b.slug, b.badge_medal_type, COUNT(*) AS "times!", MIN(bu.created_at) AS "created_at!"
             FROM badges_users bu
             JOIN badges b USING (badge_id)
            WHERE bu.user_id = $1 AND bu.active AND bu.created_at >= $2 AND bu.created_at < $3
            GROUP BY b.badge_id
            ORDER BY b.badge_medal_type DESC, b.name"#,
        user_id,
        from as DateTime,
        until as DateTime
    )
    .fetch_all(&mut *db)
    .await
    .map_err(CoreError::from)
}

async fn mentions(
    user_id: i64,
    vis: &Visibility,
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<i64, CoreError> {
    let query = sql::select()
        .from("messages m")
        .select("COUNT(*)")
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?
        .and_where_with_args("m.created_at >= $n", vec![from])?
        .and_where_with_args("m.created_at < $n", vec![until])?
        .and_where_with_args("m.user_id IS DISTINCT FROM $n", vec![user_id])?
        .and_where_with_args(
            "EXISTS (SELECT 1 FROM jsonb_array_elements(COALESCE(m.flags->'mentions', '[]'::jsonb)) e WHERE \
             (e->>1)::bigint = $n)",
            vec![user_id],
        )?;

    vis.restrict_messages(query, "m")?
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await
        .map_err(CoreError::from)
}

async fn percentile(
    user_id: i64,
    vis: &Visibility,
    (from, until): (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Option<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"WITH counts AS (
               SELECT user_id, COUNT(*) AS n
                 FROM messages
                WHERE forum_id = ANY($1)
                  AND user_id IS NOT NULL
                  AND NOT deleted
                  AND NOT draft
                  AND created_at >= $2
                  AND created_at < $3
                GROUP BY user_id
           )
           SELECT (100 * COUNT(*) FILTER (WHERE n < (SELECT n FROM counts WHERE user_id = $4)) / NULLIF(COUNT(*), 0))::bigint
             FROM counts"#,
        &vis.forum_ids,
        from as DateTime,
        until as DateTime,
        user_id
    )
    .fetch_one(&mut *db)
    .await
    .map_err(CoreError::from)
}

async fn best_ids(
    user_id: i64,
    vis: &Visibility,
    bounds: (DateTime, DateTime),
    db: &mut PgConnection,
) -> Result<Vec<i64>, CoreError> {
    authored_base(user_id, vis, Some(bounds))?
        .select("m.message_id")
        .and_where("m.upvotes > 0")
        .order_by("m.upvotes - m.downvotes DESC")
        .order_by("m.created_at DESC")
        .order_by("m.message_id DESC")
        .limit(BEST_MESSAGES)
        .into_query_scalar()
        .fetch_all(&mut *db)
        .await
        .map_err(CoreError::from)
}
