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

use std::collections::HashSet;

use cf_core::CoreError;
use cf_query_builder as sql;
use jiff_sqlx::DateTime;
use serde::Serialize;
use sqlx::{Acquire, PgConnection, PgExecutor};

use super::{ResizeImageJob, is_scalable};
use crate::auditing::{self, Act, Auditable};
use crate::messages::{Message, MessageWithThread, with_threads, with_user_flags};
use crate::pagination::checked_page_count;
use crate::visibility::Visibility;

pub(super) struct NewMedium<'a> {
    pub filename: &'a str,
    pub orig_name: &'a str,
    pub content_type: &'a str,
    pub owner_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Medium {
    pub medium_id: i64,
    pub filename: String,
    pub orig_name: String,
    pub content_type: String,
    pub owner_id: Option<i64>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

impl Auditable for Medium {
    const RELATION: &'static str = "media";

    fn audit_id(&self) -> i64 {
        self.medium_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

#[derive(Debug, Clone)]
pub struct ListedImage {
    pub medium_id: i64,
    pub filename: String,
    pub orig_name: String,
    pub owner_id: Option<i64>,
    pub owner_name: Option<String>,
    pub created_at: DateTime,
}

#[derive(Debug, Clone)]
pub struct ImagePage {
    pub images: Vec<ListedImage>,
    pub pages: i64,
}

pub(super) struct Delivery {
    pub medium_id: i64,
    pub content_type: String,
}

pub(super) async fn create(new: &NewMedium<'_>, db: &mut PgConnection) -> Result<i64, CoreError> {
    let mut tx = db.begin().await?;

    let medium = sqlx::query_as!(
        Medium,
        r#"
        INSERT INTO media (filename, orig_name, content_type, owner_id, created_at, updated_at)
        VALUES ($1, $2, $3, $4, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING medium_id, filename, orig_name, content_type, owner_id, created_at, updated_at
        "#,
        new.filename,
        new.orig_name,
        new.content_type,
        new.owner_id
    )
    .fetch_one(&mut *tx)
    .await?;

    if is_scalable(new.content_type) {
        ResizeImageJob::enqueue(medium.medium_id, &mut tx).await?;
    }

    auditing::audit(&medium, Act::Create, new.owner_id, &mut tx).await?;

    tx.commit().await?;

    Ok(medium.medium_id)
}

pub async fn get_image(medium_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Medium>, CoreError> {
    sqlx::query_as!(
        Medium,
        r#"
        SELECT medium_id, filename, orig_name, content_type, owner_id, created_at, updated_at
        FROM media
        WHERE medium_id = $1
        "#,
        medium_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn list_images(page: i64, per_page: i64, db: &mut PgConnection) -> Result<Option<ImagePage>, CoreError> {
    let total = sqlx::query_scalar!(r#"SELECT COUNT(*) AS "count!" FROM media"#)
        .fetch_one(&mut *db)
        .await?;
    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let images = sqlx::query_as!(
        ListedImage,
        r#"
        SELECT media.medium_id, media.filename, media.orig_name, media.owner_id,
               users.username AS "owner_name?", media.created_at
        FROM media
        LEFT JOIN users ON users.user_id = media.owner_id
        ORDER BY media.created_at DESC, media.medium_id DESC
        LIMIT $1 OFFSET $2
        "#,
        per_page,
        (page - 1) * per_page
    )
    .fetch_all(&mut *db)
    .await?;

    Ok(Some(ImagePage { images, pages }))
}

pub async fn image_messages(
    medium_id: i64,
    vis: &Visibility,
    db: &mut PgConnection,
) -> Result<Vec<MessageWithThread>, CoreError> {
    let query = sql::select()
        .from("messages m")
        .and_where_with_args(
            "m.message_id IN (SELECT message_id FROM messages_media WHERE medium_id = $n)",
            vec![medium_id],
        )?
        .and_where_with_args("m.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

    let query = vis.restrict_messages(with_user_flags(query.select("m.*"), vis.user_id)?, "m")?;

    let messages: Vec<Message> = query
        .order_by("m.created_at DESC")
        .order_by("m.message_id DESC")
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    with_threads(messages, db).await
}

pub(super) async fn delete(medium: &Medium, user_id: Option<i64>, db: &mut PgConnection) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;

    auditing::audit(medium, Act::Destroy, user_id, &mut tx).await?;

    sqlx::query!("DELETE FROM media WHERE medium_id = $1", medium.medium_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(())
}

pub(super) async fn orphans(after_id: i64, limit: i64, db: impl PgExecutor<'_>) -> Result<Vec<Medium>, CoreError> {
    sqlx::query_as!(
        Medium,
        r#"
        SELECT medium_id, filename, orig_name, content_type, owner_id, created_at, updated_at
        FROM media
        WHERE medium_id > $1
          AND created_at < (NOW() AT TIME ZONE 'utc') - INTERVAL '14 days'
          AND NOT EXISTS (SELECT 1 FROM messages_media WHERE messages_media.medium_id = media.medium_id)
        ORDER BY medium_id
        LIMIT $2
        "#,
        after_id,
        limit
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub(super) async fn referenced_in_content(
    filenames: &[&str],
    db: impl PgExecutor<'_>,
) -> Result<HashSet<String>, CoreError> {
    let names = filenames.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    let patterns = filenames
        .iter()
        .map(|name| format!("%/images/{}%", sql::escape_like(name)))
        .collect::<Vec<_>>();

    let referenced = sqlx::query_scalar!(
        r#"
        SELECT f.filename AS "filename!"
        FROM unnest($1::text[], $2::text[]) AS f(filename, pattern)
        WHERE
          EXISTS (SELECT 1 FROM messages WHERE content LIKE f.pattern)
          OR EXISTS (SELECT 1 FROM priv_messages WHERE body LIKE f.pattern)
          OR EXISTS (SELECT 1 FROM advent_calendar_days WHERE content LIKE f.pattern)
        "#,
        &names,
        &patterns
    )
    .fetch_all(db)
    .await?;

    Ok(referenced.into_iter().collect())
}

pub(super) async fn delivery(filename: &str, db: impl PgExecutor<'_>) -> Result<Option<Delivery>, CoreError> {
    sqlx::query_as!(Delivery, "SELECT medium_id, content_type FROM media WHERE filename = $1", filename)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub(super) async fn filename(medium_id: i64, db: impl PgExecutor<'_>) -> Result<Option<String>, CoreError> {
    sqlx::query_scalar!("SELECT filename FROM media WHERE medium_id = $1", medium_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub(super) async fn recent_guest_uploads(db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    let count = sqlx::query_scalar!(
        r#"
        SELECT COUNT(*) AS "count!"
        FROM media
        WHERE owner_id IS NULL AND created_at > (NOW() AT TIME ZONE 'utc') - INTERVAL '1 hour'
        "#
    )
    .fetch_one(db)
    .await?;

    Ok(count)
}
