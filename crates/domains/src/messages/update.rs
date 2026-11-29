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
use cf_core::validations::FieldErrors;
use cf_jobs::EnqueueOpts;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::{DateTime, ToSqlx};
use serde::Serialize;
use sqlx::types::Json;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::create::{self, NewMessage, optional};
use super::jobs::{IndexMessageImagesJob, NotifyMentionsJob, mentioned_users};
use super::{Message, MessageRef};
use crate::auditing::{self, Act, Auditable};
use crate::effects::Effects;
use crate::search::IndexMessageJob;
use crate::settings::Options;
use crate::tags::ResolvedTags;

#[derive(Debug, Clone)]
pub struct Editor {
    pub user_id: Option<i64>,
    pub name: String,
    pub change_author: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct UpdateOptions<'a> {
    pub create_tags: bool,
    pub delete_versions: bool,
    pub settings: &'a Options,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct MessageVersion {
    pub message_version_id: i64,
    pub message_id: i64,
    pub subject: String,
    pub content: String,
    pub user_id: Option<i64>,
    pub author: String,
    pub created_at: DateTime,
}

pub async fn validate(
    input: &NewMessage,
    original: &Message,
    tags: &ResolvedTags,
    settings: &Options,
    create_tags: bool,
    db: &mut PgConnection,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    create::validate_author(&mut errors, input, settings);
    create::validate_subject(&mut errors, input, settings);
    create::validate_content(&mut errors, input, settings);
    create::validate_contact(&mut errors, input, settings);
    create::validate_tags(&mut errors, &input.tags, tags, settings, create_tags, &mut *db).await?;

    if input.author != original.author && create::author_taken(&input.author, input.user_id, &mut *db).await? {
        errors.add("author", "Dieser Name ist bereits vergeben.");
    }

    Ok(errors)
}

pub async fn update_message(
    target: MessageRef<'_>,
    input: &NewMessage,
    tags: &ResolvedTags,
    mentions: &[(String, i64, bool)],
    editor: &Editor,
    opts: UpdateOptions<'_>,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let original = target.message;
    let message_id = original.message_id;
    let previous = mentioned_users(original);
    let mut tx = db.begin().await?;

    validate(input, original, tags, opts.settings, opts.create_tags, &mut tx)
        .await?
        .into_result()?;

    let old = sqlx::query!("SELECT subject, content FROM messages WHERE message_id = $1 FOR UPDATE", message_id)
        .fetch_one(&mut *tx)
        .await?;

    let mut old_tags = sqlx::query_scalar!("SELECT tag_id FROM messages_tags WHERE message_id = $1", message_id)
        .fetch_all(&mut *tx)
        .await?;
    old_tags.sort_unstable();
    old_tags.dedup();

    let mut new_tags = tags.tags.iter().map(|tag| tag.tag_id).collect::<Vec<_>>();
    new_tags.sort_unstable();
    new_tags.dedup();

    let tags_changed = old_tags != new_tags || !tags.unknown.is_empty();
    let now = Timestamp::now().to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    if opts.delete_versions {
        sqlx::query!("DELETE FROM message_versions WHERE message_id = $1", message_id)
            .execute(&mut *tx)
            .await?;
    } else if old.subject != input.subject || old.content != input.content || tags_changed {
        sqlx::query!(
            r#"
            INSERT INTO message_versions (message_id, subject, content, user_id, author, created_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
            message_id,
            &old.subject,
            &old.content,
            editor.user_id,
            &editor.name,
            now
        )
        .execute(&mut *tx)
        .await?;
    }

    let message: Message = sqlx::query_as(
        r#"
        UPDATE messages
        SET subject = $2,
            content = $3,
            email = $4,
            homepage = $5,
            problematic_site = $6,
            author = CASE WHEN $7 THEN $8 ELSE author END,
            flags = jsonb_set(COALESCE(flags, '{}'::jsonb), '{mentions}', $9),
            format = CASE WHEN format = 'markdown-blog' THEN format ELSE 'markdown' END,
            editor_id = $10,
            edit_author = $11,
            updated_at = $12
        WHERE message_id = $1
        RETURNING *
        "#,
    )
    .bind(message_id)
    .bind(&input.subject)
    .bind(&input.content)
    .bind(optional(&input.email))
    .bind(optional(&input.homepage))
    .bind(optional(&input.problematic_site))
    .bind(editor.change_author)
    .bind(&input.author)
    .bind(Json(mentions))
    .bind(editor.user_id)
    .bind(&editor.name)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;

    create::replace_tags(message_id, tags, opts.create_tags, editor.user_id, &mut tx).await?;
    auditing::audit(&message, Act::Update, editor.user_id, &mut tx).await?;

    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(NotifyMentionsJob { message_id, previous }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new().thread_changed(target.forum, target.thread, &original.tags))
}

pub async fn versions(message_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<MessageVersion>, CoreError> {
    sqlx::query_as!(
        MessageVersion,
        r#"
        SELECT message_version_id, message_id, subject, content, user_id, author, created_at
        FROM message_versions
        WHERE message_id = $1
        ORDER BY created_at DESC, message_version_id DESC
        "#,
        message_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

impl Auditable for MessageVersion {
    const RELATION: &'static str = "message_versions";

    fn audit_id(&self) -> i64 {
        self.message_version_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

pub async fn get_version(
    message_id: i64,
    version_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<MessageVersion>, CoreError> {
    let version = sqlx::query_as!(
        MessageVersion,
        r#"
        SELECT message_version_id, message_id, subject, content, user_id, author, created_at
        FROM message_versions
        WHERE message_version_id = $1 AND message_id = $2
        "#,
        version_id,
        message_id
    )
    .fetch_optional(db)
    .await?;

    Ok(version)
}

pub async fn delete_version(version: &MessageVersion, user_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;

    sqlx::query!("DELETE FROM message_versions WHERE message_version_id = $1", version.message_version_id)
        .execute(&mut *tx)
        .await?;

    auditing::audit(version, Act::Destroy, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    Ok(())
}
