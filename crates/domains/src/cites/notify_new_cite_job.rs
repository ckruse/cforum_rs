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
use cf_jobs::{EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use super::CiteNotificationMailerJob;
use crate::effects::Effects;
use crate::notifications::{self, ObjectType};
use crate::settings::Notify;
use crate::{AppState, cites, paths};

#[derive(Serialize, Deserialize)]
pub struct NotifyNewCiteJob {
    pub cite_id: i64,
}

impl Job for NotifyNewCiteJob {
    const NAME: &'static str = "NotifyNewCiteJob";
    const QUEUE: &'static str = "default";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),

    #[error("job error: {0}")]
    Job(#[from] cf_jobs::JobError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        Self::Retry(value.to_string())
    }
}

impl WorkerJob<AppState> for NotifyNewCiteJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        notify(&state, self.cite_id).await?;
        Ok(())
    }
}

async fn notify(state: &AppState, cite_id: i64) -> Result<(), JobError> {
    let Some(cite) = cites::get_cite(cite_id, &state.pool).await? else {
        return Ok(());
    };

    let subject = format!(
        "{} hat ein neues Zitat vorgeschlagen (Zitat #{})",
        cite.creator.as_deref().unwrap_or_default(),
        cite.cite_id
    );
    let path = paths::cite_url(&state.config, cite.cite_id);

    let mut tx = state.pool.begin().await?;
    let mut effects = Effects::new();

    for (user_id, setting) in notifications::cite_watchers(cite.creator_user_id, &mut *tx).await? {
        let notification_id = notifications::create(
            user_id,
            &subject,
            &path,
            cite.cite_id,
            ObjectType::CiteCreate,
            &state.config,
            &mut tx,
        )
        .await?;

        effects =
            effects.notification(user_id, subject.clone(), paths::notification_url(&state.config, notification_id));

        if setting == Notify::Email {
            let job = CiteNotificationMailerJob {
                user_id,
                cite_id: cite.cite_id,
                subject: subject.clone(),
            };

            cf_jobs::enqueue(job, EnqueueOpts::default(), &mut tx).await?;
        }
    }

    tx.commit().await?;
    effects.apply(state).await;

    Ok(())
}
