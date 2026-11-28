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

use super::InactivityNotificationErrorMailerJob;
use crate::mail::{Mail, MailError};
use crate::{AppState, accounts, paths};

#[derive(Serialize, Deserialize)]
pub struct InactivityNotificationMailerJob {
    pub user_id: i64,
    pub years: i32,
}

impl Job for InactivityNotificationMailerJob {
    const NAME: &'static str = "InactivityNotificationMailerJob";
    const QUEUE: &'static str = "mailers";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("job error: {0}")]
    Job(#[from] cf_jobs::JobError),

    #[error("Template error: {0}")]
    TemplateError(#[from] askama::Error),

    #[error("error sending mail: {0}")]
    MailError(#[from] MailError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::MailError(ref error) if error.is_permanent() => Self::Permanent(value.to_string()),
            JobError::TemplateError(_) => Self::Permanent(value.to_string()),
            _ => Self::Retry(value.to_string()),
        }
    }
}

#[derive(Template)]
#[template(path = "users/inactivity_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    since: &'a str,
    url: &'a str,
}

#[derive(Template)]
#[template(path = "users/inactivity_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    since: &'a str,
    url: &'a str,
}

fn since(years: i32) -> String {
    match years {
        1 => "seit mindestens einem Jahr".to_owned(),
        2 => "seit mindestens zwei Jahren".to_owned(),
        3 => "seit mindestens drei Jahren".to_owned(),
        4 => "seit mindestens vier Jahren".to_owned(),
        5 => "seit mindestens fünf Jahren".to_owned(),
        _ => format!("seit mindestens {years} Jahren"),
    }
}

impl WorkerJob<AppState> for InactivityNotificationMailerJob {
    async fn execute(&self, state: AppState, job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let Some(user) = accounts::get_active_user(self.user_id, &state.pool)
            .await
            .map_err(JobError::from)?
        else {
            return Ok(());
        };

        let Some(to_email) = user.email else {
            return Ok(());
        };

        let since = since(self.years);
        let url = paths::reset_password_url(&state.config);

        let html = Html {
            username: &user.username,
            since: &since,
            url: &url,
        }
        .render()
        .map_err(JobError::from)?;

        let text = Txt {
            username: &user.username,
            since: &since,
            url: &url,
        }
        .render()
        .map_err(JobError::from)?;

        let sent = state
            .outbox
            .send(Mail {
                to_email: to_email.clone(),
                to_name: user.username.clone(),
                bcc_sender: true,
                subject: "SELFHTML – Inaktivitätswarnung".to_owned(),
                html,
                text,
            })
            .await;

        if let Err(error) = sent {
            if error.is_permanent() || job.is_last_try() {
                let mailer = InactivityNotificationErrorMailerJob {
                    username: user.username,
                    email: to_email,
                    error: error.to_string(),
                };

                let mut conn = state.pool.acquire().await?;
                cf_jobs::enqueue(mailer, EnqueueOpts::default(), &mut conn)
                    .await
                    .map_err(JobError::from)?;
            }

            return Err(JobError::from(error).into());
        }

        if let Err(error) = accounts::mark_inactivity_notified(self.user_id, &state.pool).await {
            tracing::error!(%error, user_id = self.user_id, "could not mark inactivity notification as sent");
        }

        Ok(())
    }
}
