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
use sqlx::PgExecutor;

use crate::messages::Message;

mod delete_section_job;
pub mod finder;
mod index_message_job;
pub mod query;
mod reindex_messages_job;
pub mod sections;

#[cfg(test)]
mod tests;

pub use delete_section_job::DeleteSearchSectionJob;
pub use index_message_job::IndexMessageJob;
pub use reindex_messages_job::ReindexMessagesJob;

pub const SEARCH_DICT: &str = "german";
pub const DOCUMENTS_PER_STEP: i64 = 1000;

pub struct Document<'a> {
    pub section_id: i32,
    pub reference_id: i64,
    pub forum_id: Option<i64>,
    pub user_id: Option<i64>,
    pub url: &'a str,
    pub relevance: f64,
    pub author: &'a str,
    pub title: &'a str,
    pub content: &'a str,
    pub created_at: DateTime,
    pub tags: &'a [String],
}

pub fn relevance(base: f64, message: &Message) -> f64 {
    let score = f64::from(message.upvotes - message.downvotes) / 10.0;
    let accepted = if message.flags.accepted { 0.5 } else { 0.0 };
    let year = format!("0.0{}", message.created_at.to_jiff().year())
        .parse::<f64>()
        .unwrap_or_default();

    base + score + accepted + year
}

pub async fn remove_message_documents(message_ids: &[i64], db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        r#"
        DELETE FROM search_documents
        WHERE
            reference_id = ANY($1)
            AND search_section_id IN (SELECT search_section_id FROM search_sections WHERE section_type = 'forum')
        "#,
        message_ids
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn remove_other_forum_documents(
    reference_id: i64,
    keep_section_id: i32,
    db: impl PgExecutor<'_>,
) -> Result<(), CoreError> {
    sqlx::query!(
        r#"
        DELETE FROM search_documents
        WHERE
            reference_id = $1
            AND search_section_id <> $2
            AND search_section_id IN (SELECT search_section_id FROM search_sections WHERE section_type = 'forum')
        "#,
        reference_id,
        keep_section_id
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn delete_section_documents_step(
    search_section_id: i32,
    limit: i64,
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    let deleted = sqlx::query!(
        r#"
        DELETE FROM search_documents
        WHERE search_document_id IN (
            SELECT search_document_id FROM search_documents WHERE search_section_id = $1 LIMIT $2
        )
        "#,
        search_section_id,
        limit
    )
    .execute(db)
    .await?;

    Ok(deleted.rows_affected())
}

pub async fn delete_forum_documents_step(forum_id: i64, limit: i64, db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let deleted = sqlx::query!(
        r#"
        DELETE FROM search_documents
        WHERE search_document_id IN (
            SELECT search_document_id FROM search_documents WHERE forum_id = $1 LIMIT $2
        )
        "#,
        forum_id,
        limit
    )
    .execute(db)
    .await?;

    Ok(deleted.rows_affected())
}

pub async fn remove_cite_documents(cite_ids: &[i64], db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        r#"
        DELETE FROM search_documents
        WHERE reference_id = ANY($1)
          AND search_section_id IN (SELECT search_section_id FROM search_sections WHERE section_type = 'cites')
        "#,
        cite_ids
    )
    .execute(db)
    .await?;

    Ok(())
}

pub async fn upsert_document(document: &Document<'_>, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        r#"
        INSERT INTO search_documents (
          search_section_id, reference_id, forum_id, user_id, url, relevance, author, title, content,
          document_created, lang, tags
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        ON CONFLICT (reference_id, search_section_id) DO UPDATE
        SET
          forum_id = EXCLUDED.forum_id,
          user_id = EXCLUDED.user_id,
          url = EXCLUDED.url,
          relevance = EXCLUDED.relevance,
          author = EXCLUDED.author,
          title = EXCLUDED.title,
          content = EXCLUDED.content,
          document_created = EXCLUDED.document_created,
          lang = EXCLUDED.lang,
          tags = EXCLUDED.tags
        "#,
        document.section_id,
        document.reference_id,
        document.forum_id,
        document.user_id,
        document.url,
        document.relevance,
        document.author,
        document.title,
        document.content,
        document.created_at,
        SEARCH_DICT,
        document.tags
    )
    .execute(db)
    .await?;

    Ok(())
}
