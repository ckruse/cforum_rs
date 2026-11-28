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

mod cleanup_job;

pub use cleanup_job::AuditingCleanupJob;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Create,
    Update,
    Destroy,
    Autodestroy,
    Merge,
    Retag,
    Confirm,
    Archive,
    ArchiveDelete,
    Restore,
    FlagNoAnswer,
    UnflagNoAnswer,
    Sticky,
    Unsticky,
    NoArchive,
    DoArchive,
    Move,
    Split,
    AcceptedScore,
    AcceptedNoUnscore,
    BadgeGained,
    BadgeRemoved,
    BadgeActivated,
    BadgeDeactivated,
}

impl Act {
    pub fn as_str(&self) -> &'static str {
        match self {
            Act::Create => "create",
            Act::Update => "update",
            Act::Destroy => "destroy",
            Act::Autodestroy => "autodestroy",
            Act::Merge => "merge",
            Act::Retag => "retag",
            Act::Confirm => "confirm",
            Act::Archive => "archive",
            Act::ArchiveDelete => "archive-del",
            Act::Restore => "restore",
            Act::FlagNoAnswer => "flag-no-answer",
            Act::UnflagNoAnswer => "unflag-no-answer",
            Act::Sticky => "sticky",
            Act::Unsticky => "unsticky",
            Act::NoArchive => "no-archive-yes",
            Act::DoArchive => "no-archive-no",
            Act::Move => "move",
            Act::Split => "split",
            Act::AcceptedScore => "accepted-score",
            Act::AcceptedNoUnscore => "accepted-no-unscore",
            Act::BadgeGained => "badge-gained",
            Act::BadgeRemoved => "badge-removed",
            Act::BadgeActivated => "badge-activated",
            Act::BadgeDeactivated => "badge-deactivated",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub auditing_id: i64,
    pub relation: String,
    pub relid: i64,
    pub act: String,
    pub user_id: Option<i64>,
    pub username: Option<String>,
    pub author: Option<String>,
    pub edit_author: Option<String>,
    pub contents_username: Option<String>,
    pub label: Option<String>,
    pub label_extra: Option<String>,
    pub target_id: Option<i64>,
    pub target_key: Option<String>,
    pub link_message_id: Option<i64>,
    pub link_thread_slug: Option<String>,
    pub link_forum_id: Option<i64>,
    pub link_deleted: Option<bool>,
    pub created_at: DateTime,
}

#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub from: Option<DateTime>,
    pub to: Option<DateTime>,
    pub relations: Vec<String>,
}

pub trait Auditable {
    const RELATION: &'static str;

    fn audit_id(&self) -> i64;
    fn serialize(&self, db: &mut PgConnection) -> impl Future<Output = Result<serde_json::Value, CoreError>> + Send;
}

pub async fn audit<T: Auditable>(
    obj: &T,
    act: Act,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let contents = obj.serialize(&mut *db).await?;

    sqlx::query!(
        r#"
        INSERT INTO auditing (relation, relid, act, contents, user_id, created_at)
        VALUES ($1, $2, $3, $4, $5, NOW() AT TIME ZONE 'utc')
        "#,
        T::RELATION,
        obj.audit_id(),
        act.as_str(),
        contents,
        user_id
    )
    .execute(&mut *db)
    .await?;

    Ok(())
}

pub fn to_json(value: &impl serde::Serialize) -> Result<serde_json::Value, CoreError> {
    serde_json::to_value(value).map_err(|e| CoreError::General(e.to_string()))
}

pub async fn count_audit_entries(filter: &AuditFilter, db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    let count = sqlx::query_scalar!(
        r#"
        SELECT COUNT(*) AS "count!"
        FROM auditing a
        WHERE ($1::timestamp IS NULL OR a.created_at >= $1)
          AND ($2::timestamp IS NULL OR a.created_at < $2)
          AND (cardinality($3::text[]) = 0 OR a.relation = ANY($3))
        "#,
        filter.from as Option<DateTime>,
        filter.to as Option<DateTime>,
        &filter.relations
    )
    .fetch_one(db)
    .await?;

    Ok(count)
}

pub async fn list_audit_entries(
    filter: &AuditFilter,
    limit: i64,
    offset: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<AuditEntry>, CoreError> {
    let entries = sqlx::query_as!(
        AuditEntry,
        r#"
        SELECT a.auditing_id,
               a.relation,
               a.relid,
               a.act,
               a.user_id::bigint AS user_id,
               u.username AS "username?",
               a.contents->>'author' AS author,
               a.contents->>'edit_author' AS edit_author,
               a.contents->>'username' AS contents_username,
               CASE a.relation
                 WHEN 'messages' THEN a.contents->>'subject'
                 WHEN 'message_versions' THEN a.contents->>'subject'
                 WHEN 'threads' THEN (
                   SELECT m->>'subject'
                   FROM json_array_elements(a.contents->'messages') m
                   WHERE m->>'message_id' = a.contents->>'message_id'
                   LIMIT 1
                 )
                 WHEN 'moderation_queue' THEN msg.subject
                 WHEN 'close_votes' THEN a.contents->'message'->>'subject'
                 WHEN 'close_votes_voters' THEN a.contents->'close_vote'->'message'->>'subject'
                 WHEN 'scores' THEN a.contents->>'value'
                 WHEN 'users' THEN a.contents->>'username'
                 WHEN 'tags' THEN a.contents->>'tag_name'
                 WHEN 'tag_synonyms' THEN a.contents->'tag'->>'tag_name'
                 WHEN 'media' THEN a.contents->>'orig_name'
                 WHEN 'redirections' THEN a.contents->>'path'
                 WHEN 'advent_calendar_days' THEN a.contents->>'subject'
                 WHEN 'cites' THEN a.contents->>'author'
                 WHEN 'settings' THEN sf.short_name
                 ELSE a.contents->>'name'
               END AS label,
               CASE a.relation
                 WHEN 'tag_synonyms' THEN a.contents->>'synonym'
                 WHEN 'redirections' THEN a.contents->>'destination'
                 WHEN 'advent_calendar_days' THEN a.contents->>'date'
                 WHEN 'cites' THEN a.contents->>'cite'
                 WHEN 'settings' THEN su.username
               END AS label_extra,
               l.target_id,
               l.target_key,
               l.link_message_id,
               t.slug AS "link_thread_slug?",
               t.forum_id AS "link_forum_id?",
               msg.deleted AS "link_deleted?",
               a.created_at
        FROM auditing a
        CROSS JOIN LATERAL (
          SELECT CASE a.relation
                   WHEN 'messages' THEN a.relid
                   WHEN 'threads' THEN (a.contents->>'message_id')::bigint
                   WHEN 'message_versions' THEN (a.contents->>'message_id')::bigint
                   WHEN 'moderation_queue' THEN (a.contents->>'message_id')::bigint
                   WHEN 'scores' THEN (a.contents->>'message_id')::bigint
                   WHEN 'close_votes' THEN (a.contents->'message'->>'message_id')::bigint
                   WHEN 'close_votes_voters' THEN (a.contents->'close_vote'->'message'->>'message_id')::bigint
                 END AS link_message_id,
                 CASE a.relation
                   WHEN 'badges_users' THEN (a.contents->>'badge_id')::bigint
                   WHEN 'attendees' THEN (a.contents->>'event_id')::bigint
                   WHEN 'settings' THEN (a.contents->>'forum_id')::bigint
                   WHEN 'users' THEN a.relid
                   WHEN 'forums' THEN a.relid
                   WHEN 'groups' THEN a.relid
                   WHEN 'badges' THEN a.relid
                   WHEN 'search_sections' THEN a.relid
                   WHEN 'events' THEN a.relid
                   WHEN 'redirections' THEN a.relid
                   WHEN 'advent_calendar_days' THEN a.relid
                   WHEN 'cites' THEN a.relid
                 END AS target_id,
                 CASE a.relation
                   WHEN 'tags' THEN a.contents->>'slug'
                   WHEN 'media' THEN a.contents->>'filename'
                   WHEN 'advent_calendar_days' THEN left(a.contents->>'date', 4)
                   WHEN 'settings' THEN a.contents->>'user_id'
                 END AS target_key
        ) l
        LEFT JOIN users u ON u.user_id = a.user_id
        LEFT JOIN messages msg ON msg.message_id = l.link_message_id
        LEFT JOIN threads t ON t.thread_id = msg.thread_id
        LEFT JOIN forums sf ON a.relation = 'settings' AND sf.forum_id = l.target_id
        LEFT JOIN users su ON a.relation = 'settings' AND su.user_id::text = l.target_key
        WHERE ($1::timestamp IS NULL OR a.created_at >= $1)
          AND ($2::timestamp IS NULL OR a.created_at < $2)
          AND (cardinality($3::text[]) = 0 OR a.relation = ANY($3))
        ORDER BY a.created_at DESC, a.auditing_id DESC
        LIMIT $4 OFFSET $5
        "#,
        filter.from as Option<DateTime>,
        filter.to as Option<DateTime>,
        &filter.relations,
        limit,
        offset
    )
    .fetch_all(db)
    .await?;

    Ok(entries)
}
