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
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{Cite, get_cite};
use crate::search::{Document, remove_cite_documents, sections, upsert_document};
use crate::{AppState, paths};

#[derive(Serialize, Deserialize)]
pub struct IndexCiteJob {
    pub cite_id: i64,
}

impl Job for IndexCiteJob {
    const NAME: &'static str = "IndexCiteJob";
    const QUEUE: &'static str = "default";
}

#[derive(thiserror::Error, Debug)]
pub(super) enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("job error: {0}")]
    Jobs(#[from] cf_jobs::JobError),

    #[error("search section for cites could not be created")]
    SectionNameTaken,
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::SectionNameTaken => Self::Permanent(value.to_string()),
            _ => Self::Retry(value.to_string()),
        }
    }
}

impl WorkerJob<AppState> for IndexCiteJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        index(&state, self.cite_id).await?;
        Ok(())
    }
}

async fn index(state: &AppState, cite_id: i64) -> Result<(), JobError> {
    let Some(cite) = get_cite(cite_id, &state.pool).await? else {
        remove_cite_documents(&[cite_id], &state.pool).await?;
        return Ok(());
    };

    let mut conn = state.pool.acquire().await.map_err(CoreError::from)?;
    index_cite(state, &cite, &mut conn).await
}

pub(super) async fn index_cite(state: &AppState, cite: &Cite, db: &mut PgConnection) -> Result<(), JobError> {
    let section_id = cites_section_id(state).await?;
    let url = paths::cite_url(&state.config, cite.cite_id);
    let title = format!("Zitat #{}", cite.cite_id);
    let content = cf_markdown::plain(&cite.cite);

    let document = Document {
        section_id,
        reference_id: cite.cite_id,
        forum_id: None,
        user_id: cite.user_id,
        url: &url,
        relevance: state.settings(None).search_cites_relevance.unwrap_or(1.0),
        author: &cite.author,
        title: &title,
        content: &content,
        created_at: cite.created_at,
        tags: &[],
    };

    upsert_document(&document, db).await?;

    Ok(())
}

async fn cites_section_id(state: &AppState) -> Result<i32, JobError> {
    if let Some(section_id) = sections::find_cites_section(&state.search_sections()) {
        return Ok(section_id);
    }

    let created = sections::create_cites_section(&state.pool).await?;
    state.reload_search_sections().await?;

    if let Some(section) = created {
        return Ok(section.search_section_id);
    }

    sections::find_cites_section(&state.search_sections()).ok_or(JobError::SectionNameTaken)
}
