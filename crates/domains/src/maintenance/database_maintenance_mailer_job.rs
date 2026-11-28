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

use askama::Template;
use cf_core::CoreError;
use cf_jobs::{EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::mail::{Mail, SendMailJob};
use crate::{AppState, accounts};

#[derive(Serialize, Deserialize)]
pub struct DatabaseMaintenanceMailerJob {
    pub error: Option<String>,
    pub invalid_indexes: Vec<String>,
}

impl Job for DatabaseMaintenanceMailerJob {
    const NAME: &'static str = "DatabaseMaintenanceMailerJob";
    const QUEUE: &'static str = "mailers";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("Template error: {0}")]
    TemplateError(#[from] askama::Error),

    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),

    #[error("job error: {0}")]
    Job(#[from] cf_jobs::JobError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::TemplateError(_) => Self::Permanent(value.to_string()),
            _ => Self::Retry(value.to_string()),
        }
    }
}

#[derive(Template)]
#[template(path = "maintenance/database_maintenance_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    error: Option<&'a str>,
    invalid_indexes: &'a [String],
}

#[derive(Template)]
#[template(path = "maintenance/database_maintenance_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    error: Option<&'a str>,
    invalid_indexes: &'a [String],
}

impl WorkerJob<AppState> for DatabaseMaintenanceMailerJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let admins = accounts::list_active_admins(&state.pool)
            .await
            .map_err(JobError::from)?;

        let mut tx = state.pool.begin().await.map_err(JobError::from)?;

        for admin in admins {
            let Some(to_email) = admin.email else {
                continue;
            };

            let html = Html {
                username: &admin.username,
                error: self.error.as_deref(),
                invalid_indexes: &self.invalid_indexes,
            }
            .render()
            .map_err(JobError::from)?;

            let text = Txt {
                username: &admin.username,
                error: self.error.as_deref(),
                invalid_indexes: &self.invalid_indexes,
            }
            .render()
            .map_err(JobError::from)?;

            let mail = Mail {
                to_email,
                to_name: admin.username,
                bcc_sender: false,
                subject: "Probleme bei der Datenbank-Wartung".to_owned(),
                html,
                text,
            };

            cf_jobs::enqueue(SendMailJob { mail }, EnqueueOpts::default(), &mut tx)
                .await
                .map_err(JobError::from)?;
        }

        tx.commit().await.map_err(JobError::from)?;

        Ok(())
    }
}
