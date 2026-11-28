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
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::mail::{Mail, MailError};
use crate::messages::rendering::settings_markdown_config;
use crate::{AppState, accounts, cites, paths};

#[derive(Serialize, Deserialize)]
pub struct CiteNotificationMailerJob {
    pub user_id: i64,
    pub cite_id: i64,
    pub subject: String,
}

impl Job for CiteNotificationMailerJob {
    const NAME: &'static str = "CiteNotificationMailerJob";
    const QUEUE: &'static str = "mailers";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("user #{0} not found")]
    UserNotFound(i64),

    #[error("Template error: {0}")]
    TemplateError(#[from] askama::Error),

    #[error("No mail set for user #{0}")]
    NoMail(i64),

    #[error("error sending mail: {0}")]
    MailError(#[from] MailError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::MailError(ref error) if error.is_permanent() => Self::Permanent(value.to_string()),
            JobError::NoMail(_) | JobError::UserNotFound(_) | JobError::TemplateError(_) => {
                Self::Permanent(value.to_string())
            }
            _ => Self::Retry(value.to_string()),
        }
    }
}

#[derive(Template)]
#[template(path = "notifications/cite_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    subject: &'a str,
    url: &'a str,
    content: &'a str,
}

#[derive(Template)]
#[template(path = "notifications/cite_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    subject: &'a str,
    url: &'a str,
    content: &'a str,
}

impl WorkerJob<AppState> for CiteNotificationMailerJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let user = accounts::get_active_user(self.user_id, &state.pool)
            .await
            .map_err(JobError::from)?
            .ok_or(JobError::UserNotFound(self.user_id))?;

        let Some(cite) = cites::get_cite(self.cite_id, &state.pool)
            .await
            .map_err(JobError::from)?
        else {
            return Ok(());
        };

        let to_email = user.email.ok_or(JobError::NoMail(self.user_id))?;
        let settings = state.settings(None);
        let url = paths::cite_url(&state.config, cite.cite_id);

        let html = Html {
            username: &user.username,
            subject: &self.subject,
            url: &url,
            content: &cf_markdown::render(
                &cite.cite,
                &settings_markdown_config(&state.config, &settings),
                Some("mail"),
                &[],
            ),
        }
        .render()
        .map_err(JobError::from)?;

        let text = Txt {
            username: &user.username,
            subject: &self.subject,
            url: &url,
            content: &cite.cite,
        }
        .render()
        .map_err(JobError::from)?;

        state
            .outbox
            .send(Mail {
                to_email,
                to_name: user.username,
                bcc_sender: false,
                subject: format!("neue Benachrichtigung: „{}“", self.subject),
                html,
                text,
            })
            .await
            .map_err(JobError::from)?;

        Ok(())
    }
}
