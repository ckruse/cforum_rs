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

use std::sync::Arc;

use cf_core::CoreError;
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use jiff_sqlx::DateTime;
use serde::Serialize;
use sqlx::{Connection, PgConnection};

use crate::accounts::{self, Author, SessionUser};
use crate::auditing::{self, Act, Auditable};
use crate::effects::Effects;
use crate::forums::Forum;
use crate::groups::AccessLevel;
use crate::messages::jobs::ModerationMailerJob;
use crate::messages::{self, Message, MessageRef, MessageWithThread, deletion, no_answer};
use crate::pagination::checked_page_count;
use crate::threads;

pub const DEFAULT_ENTRIES_LIMIT: i64 = 50;
pub const MAX_URL_LENGTH: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type, Serialize)]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    OffTopic,
    NotConstructive,
    Illegal,
    Duplicate,
    Spam,
    Custom,
}

impl Reason {
    pub const ALL: [Self; 6] = [
        Self::OffTopic,
        Self::NotConstructive,
        Self::Illegal,
        Self::Duplicate,
        Self::Spam,
        Self::Custom,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OffTopic => "off-topic",
            Self::NotConstructive => "not-constructive",
            Self::Illegal => "illegal",
            Self::Duplicate => "duplicate",
            Self::Spam => "spam",
            Self::Custom => "custom",
        }
    }

    pub const PUBLIC: [Self; 5] = [
        Self::OffTopic,
        Self::NotConstructive,
        Self::Illegal,
        Self::Duplicate,
        Self::Spam,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.as_str() == value)
    }

    pub fn parse_public(value: &str) -> Option<Self> {
        Self::PUBLIC.into_iter().find(|reason| reason.as_str() == value)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OffTopic => "Der Beitrag ist außerhalb des durch dieses Forum abgedeckten Themenbereichs.",
            Self::NotConstructive => {
                "Der Beitrag ist unkonstruktiv oder provokativ und trägt zu einer Verschlechterung der Stimmung bei."
            }
            Self::Illegal => "Beitrag ist rechtlich problematisch.",
            Self::Duplicate => "Der Beitrag ist ein Duplikat eines anderen Beitrags.",
            Self::Spam => "Beitrag ist Spam.",
            Self::Custom => "sonstiger Grund",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type, Serialize)]
#[sqlx(type_name = "varchar", rename_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum ResolutionAction {
    None,
    Delete,
    Manual,
    Close,
    NoArchive,
}

impl ResolutionAction {
    pub const CHOICES: [Self; 5] = [Self::None, Self::Manual, Self::NoArchive, Self::Close, Self::Delete];

    pub fn choices(archived: bool) -> Vec<Self> {
        Self::CHOICES
            .into_iter()
            .filter(|action| !archived || !matches!(action, Self::Close | Self::NoArchive))
            .collect()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Delete => "delete",
            Self::Manual => "manual",
            Self::Close => "close",
            Self::NoArchive => "no-archive",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::CHOICES.into_iter().find(|action| action.as_str() == value)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "kein Eingriff",
            Self::Delete => "Beitrag und Kind-Beiträge gelöscht",
            Self::Manual => "manueller Eingriff",
            Self::Close => "Beitrag und Kind-Beiträge gesperrt",
            Self::NoArchive => "Thread auf „nicht archivieren“ gesetzt",
        }
    }

    pub fn choice(self) -> &'static str {
        match self {
            Self::None => "nicht eingreifen",
            Self::Delete => "Beitrag und Kind-Beiträge löschen",
            Self::Manual => "manueller Eingriff",
            Self::Close => "Beitrag und Kind-Beiträge sperren",
            Self::NoArchive => "Thread auf „nicht archivieren“ setzen",
        }
    }

    pub fn needs_public_reason(self) -> bool {
        matches!(self, Self::Close | Self::Delete)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub moderation_queue_entry_id: i64,
    pub message_id: i64,
    pub reason: Reason,
    pub duplicate_url: Option<String>,
    pub custom_reason: Option<String>,
    pub cleared: bool,
    pub reported: i32,

    pub closer_id: Option<i64>,
    pub closer_name: Option<String>,

    pub resolution: Option<String>,
    pub resolution_action: Option<ResolutionAction>,

    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Debug, Default)]
pub struct ReportInput {
    pub reason: String,
    pub duplicate_url: String,
    pub custom_reason: String,
}

impl ReportInput {
    fn reason(&self) -> Option<Reason> {
        Reason::parse(&self.reason)
    }

    fn duplicate_url(&self) -> Option<&str> {
        if self.reason() == Some(Reason::Duplicate) {
            Some(&self.duplicate_url)
        } else {
            None
        }
    }

    fn custom_reason(&self) -> Option<&str> {
        if self.reason() == Some(Reason::Custom) {
            Some(&self.custom_reason)
        } else {
            None
        }
    }
}

pub fn validate(input: &ReportInput, max_length: usize) -> FieldErrors {
    let mut errors = FieldErrors::new();

    match input.reason() {
        Some(Reason::Duplicate) => {
            validations::required(
                &mut errors,
                "duplicate_url",
                Some(&input.duplicate_url),
                "Bitte geben Sie die URL des Original-Beitrags an.",
            );

            validations::url_format(
                &mut errors,
                "duplicate_url",
                Some(&input.duplicate_url),
                "Bitte geben Sie eine http(s)-URL an.",
                "Bitte geben Sie eine gültige URL an.",
            );

            validations::max_length(
                &mut errors,
                "duplicate_url",
                Some(&input.duplicate_url),
                MAX_URL_LENGTH,
                "Die URL ist zu lang.",
            );
        }

        Some(Reason::Custom) => {
            validations::required(
                &mut errors,
                "custom_reason",
                Some(&input.custom_reason),
                "Bitte geben Sie einen Grund an.",
            );

            validations::max_length(
                &mut errors,
                "custom_reason",
                Some(&input.custom_reason),
                max_length,
                "Der Grund ist zu lang.",
            );
        }

        Some(_) => {}
        None => errors.add("reason", "Bitte wählen Sie einen Grund aus."),
    }

    errors
}

pub async fn report(
    message: &Message,
    input: &ReportInput,
    max_length: usize,
    db: &mut PgConnection,
) -> Result<Option<Entry>, CoreError> {
    let errors = validate(input, max_length);
    let Some(reason) = input.reason().filter(|_| errors.is_empty()) else {
        return Err(CoreError::Validation(errors));
    };

    let mut tx = db.begin().await?;

    let entry = record_report(message, input, reason, &mut tx).await?;

    if let Some(entry) = &entry {
        let job = ModerationMailerJob {
            entry_id: entry.moderation_queue_entry_id,
        };

        cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    Ok(entry)
}

async fn record_report(
    message: &Message,
    input: &ReportInput,
    reason: Reason,
    db: &mut PgConnection,
) -> Result<Option<Entry>, CoreError> {
    let inserted = sqlx::query_as!(
        Entry,
        r#"
        INSERT INTO moderation_queue (message_id, reported, reason, duplicate_url, custom_reason, created_at, updated_at)
        VALUES ($1, 1, $2, $3, $4, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        ON CONFLICT (message_id) DO NOTHING
        RETURNING *
        "#,
        message.message_id,
        reason as Reason,
        input.duplicate_url(),
        input.custom_reason()
    )
    .fetch_optional(&mut *db)
    .await?;

    if inserted.is_some() {
        return Ok(inserted);
    }

    let existing = sqlx::query_as!(
        Entry,
        r#"
        SELECT *
        FROM moderation_queue
        WHERE message_id = $1
        FOR UPDATE
        "#,
        message.message_id
    )
    .fetch_one(&mut *db)
    .await?;

    let same_reason = existing.reason == reason
        && existing.duplicate_url.as_deref() == input.duplicate_url()
        && existing.custom_reason.as_deref() == input.custom_reason();

    let reopen = existing.cleared && !same_reason;

    let entry = if reopen {
        let entry = sqlx::query_as!(
            Entry,
            r#"
            UPDATE moderation_queue
            SET reported = reported + 1, cleared = false, reason = $2, duplicate_url = $3, custom_reason = $4,
                resolution = NULL, resolution_action = NULL, closer_id = NULL, closer_name = NULL,
                updated_at = NOW() AT TIME ZONE 'utc'
            WHERE moderation_queue_entry_id = $1
            RETURNING *
            "#,
            existing.moderation_queue_entry_id,
            reason as Reason,
            input.duplicate_url(),
            input.custom_reason()
        )
        .fetch_one(&mut *db)
        .await?;

        Some(entry)
    } else {
        sqlx::query!(
            r#"
            UPDATE moderation_queue
            SET reported = reported + 1, updated_at = NOW() AT TIME ZONE 'utc'
            WHERE moderation_queue_entry_id = $1
            "#,
            existing.moderation_queue_entry_id
        )
        .execute(&mut *db)
        .await?;

        None
    };

    Ok(entry)
}

pub async fn moderator_candidates(forum: &Forum, db: &mut PgConnection) -> Result<Vec<i64>, CoreError> {
    let ids = sqlx::query_scalar!(
        r#"
        SELECT u.user_id
        FROM users u
        WHERE u.active
          AND NOT u.in_deletion
          AND (
            u.admin
            OR EXISTS (
              SELECT 1
              FROM groups_users gu
              JOIN forums_groups_permissions p USING (group_id)
              WHERE gu.user_id = u.user_id AND p.forum_id = $1 AND p.permission = 'moderate'
            )
            OR (
              EXISTS (
                SELECT 1
                FROM badges_users bu
                JOIN badges b USING (badge_id)
                WHERE bu.user_id = u.user_id AND bu.active AND b.badge_type = 'moderator_tools'
              )
              AND (
                $2
                OR EXISTS (
                  SELECT 1
                  FROM groups_users gu
                  JOIN forums_groups_permissions p USING (group_id)
                  WHERE gu.user_id = u.user_id AND p.forum_id = $1 AND p.permission IN ('write', 'moderate')
                )
              )
            )
          )
        ORDER BY u.user_id
        "#,
        forum.forum_id,
        forum.user_access >= AccessLevel::Write
    )
    .fetch_all(db)
    .await?;

    Ok(ids)
}

pub async fn get_entry(entry_id: i64, db: &mut PgConnection) -> Result<Option<Entry>, CoreError> {
    let entry = sqlx::query_as!(
        Entry,
        r#"
        SELECT *
        FROM moderation_queue
        WHERE moderation_queue_entry_id = $1
        "#,
        entry_id
    )
    .fetch_optional(db)
    .await?;

    Ok(entry)
}

pub fn report_reason(entry: &Entry) -> String {
    match entry.reason {
        Reason::Custom => entry.custom_reason.clone().unwrap_or_default(),
        Reason::Duplicate => {
            format!("{} ({})", entry.reason.label(), entry.duplicate_url.as_deref().unwrap_or_default())
        }
        reason => reason.label().to_owned(),
    }
}

#[derive(Debug, Clone)]
pub struct EntryWithMessage {
    pub entry: Entry,
    pub message: MessageWithThread,
    pub closer: Option<Arc<Author>>,
}

#[derive(Debug, Clone)]
pub struct EntryPage {
    pub entries: Vec<EntryWithMessage>,
    pub total: i64,
    pub pages: i64,
}

pub async fn count_entries(forum_ids: &[i64], only_open: bool, db: &mut PgConnection) -> Result<i64, CoreError> {
    if only_open {
        return count_open_entries(forum_ids, db).await;
    }

    let count = sqlx::query_scalar!(
        r#"
        SELECT COUNT(*) AS "count!"
        FROM moderation_queue q
        JOIN messages m USING (message_id)
        WHERE m.forum_id = ANY($1)
        "#,
        forum_ids
    )
    .fetch_one(db)
    .await?;

    Ok(count)
}

pub async fn count_open_entries(forum_ids: &[i64], db: &mut PgConnection) -> Result<i64, CoreError> {
    let count = sqlx::query_scalar!(
        r#"
        SELECT COUNT(*) AS "count!"
        FROM moderation_queue q
        JOIN messages m USING (message_id)
        WHERE m.forum_id = ANY($1) AND NOT q.cleared
        "#,
        forum_ids
    )
    .fetch_one(db)
    .await?;

    Ok(count)
}

pub async fn list_entries(
    forum_ids: &[i64],
    only_open: bool,
    page: i64,
    per_page: i64,
    viewer: Option<i64>,
    db: &mut PgConnection,
) -> Result<Option<EntryPage>, CoreError> {
    let total = count_entries(forum_ids, only_open, &mut *db).await?;
    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let entries = sqlx::query_as!(
        Entry,
        r#"
        SELECT q.*
        FROM moderation_queue q
        JOIN messages m USING (message_id)
        WHERE m.forum_id = ANY($1) AND (NOT $2 OR NOT q.cleared)
        ORDER BY q.created_at DESC, q.moderation_queue_entry_id DESC
        LIMIT $3 OFFSET $4
        "#,
        forum_ids,
        only_open,
        per_page,
        (page - 1) * per_page
    )
    .fetch_all(&mut *db)
    .await?;

    let entries = attach(entries, viewer, db).await?;

    Ok(Some(EntryPage { entries, total, pages }))
}

pub async fn get_entry_with_message(
    entry_id: i64,
    viewer: Option<i64>,
    db: &mut PgConnection,
) -> Result<Option<EntryWithMessage>, CoreError> {
    let Some(entry) = get_entry(entry_id, &mut *db).await? else {
        return Ok(None);
    };

    Ok(attach(vec![entry], viewer, db).await?.pop())
}

async fn attach(
    entries: Vec<Entry>,
    viewer: Option<i64>,
    db: &mut PgConnection,
) -> Result<Vec<EntryWithMessage>, CoreError> {
    let mut closer_ids = entries.iter().filter_map(|e| e.closer_id).collect::<Vec<_>>();
    closer_ids.sort_unstable();
    closer_ids.dedup();

    let closers = accounts::load_authors(&closer_ids, &mut *db).await?;

    let message_ids = entries.iter().map(|e| e.message_id).collect::<Vec<_>>();
    let mut messages = messages::load_with_threads(message_ids, viewer, db).await?;

    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let message = messages.remove(&entry.message_id)?;
            let closer = entry.closer_id.and_then(|id| closers.get(&id).cloned());

            Some(EntryWithMessage { entry, message, closer })
        })
        .collect())
}

impl Auditable for Entry {
    const RELATION: &'static str = "moderation_queue";

    fn audit_id(&self) -> i64 {
        self.moderation_queue_entry_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

pub fn public_reason<'a>(reason: &'a str, custom_reason: &'a str) -> Result<Option<&'a str>, FieldErrors> {
    let mut errors = FieldErrors::new();

    match reason {
        "none" => return Ok(None),
        "custom" if custom_reason.is_empty() => errors.add("custom_reason", "Bitte geben Sie einen Grund an."),
        "custom" => return Ok(Some(custom_reason)),
        key if Reason::parse_public(key).is_some() => return Ok(Some(key)),
        _ => errors.add("reason", "Bitte wählen Sie einen Grund aus."),
    }

    Err(errors)
}

#[derive(Debug, Default)]
pub struct ResolveInput {
    pub resolution_action: String,
    pub resolution: String,
    pub reason: String,
    pub custom_reason: String,
    pub no_archive: bool,
}

impl ResolveInput {
    pub fn action(&self) -> Option<ResolutionAction> {
        ResolutionAction::parse(&self.resolution_action)
    }

    pub fn public_reason(&self) -> Option<&str> {
        match self.action() {
            Some(action) if action.needs_public_reason() => {
                public_reason(&self.reason, &self.custom_reason).ok().flatten()
            }
            _ => None,
        }
    }
}

pub fn validate_resolution(input: &ResolveInput, max_length: usize) -> FieldErrors {
    let mut errors = FieldErrors::new();

    let action = input.action();

    if action.is_none() {
        errors.add("resolution_action", "Bitte wählen Sie eine Aktion.");
    }

    if input.resolution.is_empty() {
        errors.add("resolution", "Bitte geben Sie eine Begründung an.");
    } else if input.resolution.chars().count() > max_length {
        errors.add("resolution", "Die Begründung ist zu lang.");
    }

    if action.is_some_and(ResolutionAction::needs_public_reason)
        && let Err(reason_errors) = public_reason(&input.reason, &input.custom_reason)
    {
        errors.merge(reason_errors);
    }

    errors
}

pub async fn resolve(
    entry: &Entry,
    input: &ResolveInput,
    target: MessageRef<'_>,
    user: &SessionUser,
    max_length: usize,
    db: &mut PgConnection,
) -> Result<Option<Effects>, CoreError> {
    validate_resolution(input, max_length).into_result()?;

    let Some(action) = input.action() else {
        return Err(CoreError::Forbidden);
    };

    let mut tx = db.begin().await?;

    let resolved = sqlx::query_as!(
        Entry,
        r#"
        UPDATE moderation_queue
        SET cleared = true, resolution = $2, resolution_action = $3, closer_id = $4, closer_name = $5,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE moderation_queue_entry_id = $1 AND NOT cleared
        RETURNING *
        "#,
        entry.moderation_queue_entry_id,
        input.resolution,
        action as ResolutionAction,
        user.user_id,
        user.username
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(resolved) = resolved else {
        return Ok(None);
    };

    auditing::audit(&resolved, Act::Update, Some(user.user_id), &mut tx).await?;

    let reason = input.public_reason();

    let effects = match action {
        ResolutionAction::Delete => deletion::delete(target, reason, input.no_archive, user.user_id, &mut tx).await?,
        ResolutionAction::Close => no_answer::forbid(target, reason, input.no_archive, user.user_id, &mut tx).await?,
        ResolutionAction::NoArchive => {
            threads::moderation::forbid_archive(target.forum, target.thread, user.user_id, &mut tx).await?
        }
        ResolutionAction::None | ResolutionAction::Manual => Effects::new(),
    };

    tx.commit().await?;

    Ok(Some(effects))
}
