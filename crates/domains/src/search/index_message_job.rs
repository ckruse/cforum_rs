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
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{Document, relevance, remove_message_documents, remove_other_forum_documents, sections, upsert_document};
use crate::forums::Forum;
use crate::messages::{Message, MessageFormat};
use crate::threads::{Thread, ThreadQuery};
use crate::{AppState, paths};

#[derive(Serialize, Deserialize)]
pub struct IndexMessageJob {
    pub message_id: i64,
}

impl Job for IndexMessageJob {
    const NAME: &'static str = "IndexMessageJob";
    const QUEUE: &'static str = "default";
}

#[derive(thiserror::Error, Debug)]
pub(super) enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("job error: {0}")]
    Jobs(#[from] cf_jobs::JobError),

    #[error("forum #{0} not found")]
    ForumNotFound(i64),

    #[error("search section name for forum #{0} is taken by another section")]
    SectionNameTaken(i64),

    #[error("search section #{0} does not exist or does not belong to a forum")]
    InvalidSection(i32),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::ForumNotFound(_) | JobError::SectionNameTaken(_) | JobError::InvalidSection(_) => {
                Self::Permanent(value.to_string())
            }
            _ => Self::Retry(value.to_string()),
        }
    }
}

impl WorkerJob<AppState> for IndexMessageJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        index(&state, self.message_id).await?;
        Ok(())
    }
}

async fn index(state: &AppState, message_id: i64) -> Result<(), JobError> {
    let forums = state.forums();

    let thread = ThreadQuery::new()
        .forums(forums.iter().map(|forum| forum.forum_id).collect())
        .message_id(message_id)
        .with_messages(true)
        .with_tags(true)
        .fetch_optional(&state.pool)
        .await?;

    let found = thread.as_ref().and_then(|thread| {
        let message = thread
            .messages
            .iter()
            .find(|message| message.message_id == message_id)?;

        Some((thread, message))
    });

    let Some((thread, message)) = found else {
        remove_message_documents(&[message_id], &state.pool).await?;
        return Ok(());
    };

    let mut conn = state.pool.acquire().await.map_err(CoreError::from)?;
    index_message(state, &forums, thread, message, &mut conn).await
}

pub(super) async fn index_message(
    state: &AppState,
    forums: &[Arc<Forum>],
    thread: &Thread,
    message: &Message,
    db: &mut PgConnection,
) -> Result<(), JobError> {
    let forum = forums
        .iter()
        .find(|forum| forum.forum_id == message.forum_id)
        .ok_or(JobError::ForumNotFound(message.forum_id))?;

    let base = state
        .settings(Some(forum.forum_id))
        .search_forum_relevance
        .unwrap_or(1.0);
    let url = paths::message_link(&state.config, Some(forum), thread, message);
    let content = plain_content(state, message);
    let tags = message
        .tags
        .iter()
        .map(|tag| tag.tag_name.to_lowercase())
        .collect::<Vec<_>>();
    let section_id = forum_section_id(state, forum).await?;

    let document = Document {
        section_id,
        reference_id: message.message_id,
        forum_id: Some(message.forum_id),
        user_id: message.user_id,
        url: &url,
        relevance: relevance(base, message),
        author: &message.author,
        title: &message.subject,
        content: &content,
        created_at: message.created_at,
        tags: &tags,
    };

    upsert_document(&document, &mut *db).await?;
    remove_other_forum_documents(message.message_id, section_id, db).await?;

    Ok(())
}

async fn forum_section_id(state: &AppState, forum: &Forum) -> Result<i32, JobError> {
    if let Some(section_id) = sections::find_forum_section(&state.search_sections(), forum.forum_id) {
        return Ok(section_id);
    }

    let created = sections::create_forum_section(forum, &state.pool).await?;
    state.reload_search_sections().await?;

    if let Some(section) = created {
        return Ok(section.search_section_id);
    }

    sections::find_forum_section(&state.search_sections(), forum.forum_id)
        .ok_or(JobError::SectionNameTaken(forum.forum_id))
}

fn plain_content(state: &AppState, message: &Message) -> String {
    match message.format {
        MessageFormat::Cforum => {
            cf_markdown::plain(&cf_markdown::legacy::to_markdown(&message.content, &state.config.base_url))
        }

        _ => cf_markdown::plain(&message.content),
    }
}
