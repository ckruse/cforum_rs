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

use std::time::Duration;

use cf_core::CoreError;
use cf_jobs::{Job, WorkerJob};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::index_message_job::{JobError, index_message};
use crate::AppState;
use crate::threads::{self, Thread};
use crate::visibility::{Deleted, Visibility};

const BATCH_SIZE: i64 = 500;
const BATCH_PAUSE: Duration = Duration::from_secs(1);

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct ReindexMessagesJob {
    #[serde(default)]
    pub after_thread_id: i64,
    #[serde(default)]
    pub search_section_ids: Vec<i32>,
}

impl Job for ReindexMessagesJob {
    const NAME: &'static str = "ReindexMessagesJob";
    const QUEUE: &'static str = "default";
    const TIMEOUT: Option<SignedDuration> = None;
}

impl WorkerJob<AppState> for ReindexMessagesJob {
    async fn execute(&self, state: AppState, job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        reindex(self, &state, job.id).await?;
        Ok(())
    }
}

async fn reindex(job: &ReindexMessagesJob, state: &AppState, job_id: i64) -> Result<(), JobError> {
    let forums = state.forums();
    let visibility = Visibility {
        forum_ids: forum_ids(job, state)?,
        user_id: None,
        view_all_forum_ids: vec![],
        deleted: Deleted::Hide,
    };

    let mut after = job.after_thread_id;
    let mut indexed = 0;

    loop {
        let mut tx = state.pool.begin().await.map_err(CoreError::from)?;

        let mut batch: Vec<Thread> = sqlx::query_as(
            "SELECT * FROM threads WHERE thread_id > $1 AND forum_id = ANY($2) ORDER BY thread_id LIMIT $3",
        )
        .bind(after)
        .bind(&visibility.forum_ids)
        .bind(BATCH_SIZE)
        .fetch_all(&mut *tx)
        .await
        .map_err(CoreError::from)?;

        let Some(last) = batch.last() else {
            break;
        };
        after = last.thread_id;

        threads::load_messages(&mut batch, &visibility, &mut tx).await?;
        threads::load_tags(&mut batch, &mut *tx).await?;

        for thread in &batch {
            for message in &thread.messages {
                index_message(state, &forums, thread, message, &mut tx).await?;
                indexed += 1;
            }
        }

        let thread_ids = batch.iter().map(|thread| thread.thread_id).collect::<Vec<_>>();
        remove_invisible(&thread_ids, &mut tx).await?;
        save_progress(job, job_id, after, &mut tx).await?;

        tx.commit().await.map_err(CoreError::from)?;

        tracing::info!(after, indexed, "reindexed search batch");

        tokio::time::sleep(BATCH_PAUSE).await;
    }

    Ok(())
}

fn forum_ids(job: &ReindexMessagesJob, state: &AppState) -> Result<Vec<i64>, JobError> {
    if job.search_section_ids.is_empty() {
        return Ok(state.forums().iter().map(|forum| forum.forum_id).collect());
    }

    let sections = state.search_sections();

    job.search_section_ids
        .iter()
        .map(|section_id| {
            sections
                .iter()
                .find(|section| section.search_section_id == *section_id)
                .and_then(|section| section.forum_id)
                .ok_or(JobError::InvalidSection(*section_id))
        })
        .collect()
}

async fn save_progress(
    job: &ReindexMessagesJob,
    job_id: i64,
    after_thread_id: i64,
    db: &mut PgConnection,
) -> Result<(), JobError> {
    let progress = ReindexMessagesJob {
        after_thread_id,
        ..job.clone()
    };

    cf_jobs::update_payload(job_id, &progress, db).await?;

    Ok(())
}

async fn remove_invisible(thread_ids: &[i64], db: &mut PgConnection) -> Result<(), JobError> {
    sqlx::query!(
        r#"
        DELETE FROM search_documents d
        USING messages m, search_sections s
        WHERE
          s.search_section_id = d.search_section_id
          AND s.section_type = 'forum'
          AND m.message_id = d.reference_id
          AND m.thread_id = ANY($1)
          AND (m.deleted OR m.draft)
        "#,
        thread_ids
    )
    .execute(db)
    .await
    .map_err(CoreError::from)?;

    Ok(())
}
