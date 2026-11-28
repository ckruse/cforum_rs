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
use crate::{AppState, accounts, paths, priv_messages};

#[derive(Serialize, Deserialize)]
pub struct PrivMessageMailerJob {
    pub priv_message_id: i64,
}

impl Job for PrivMessageMailerJob {
    const NAME: &'static str = "PrivMessageMailerJob";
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
#[template(path = "mails/priv_message_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    sender: &'a str,
    url: &'a str,
    content: &'a str,
}

#[derive(Template)]
#[template(path = "mails/priv_message_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    sender: &'a str,
    url: &'a str,
    content: &'a str,
}

impl WorkerJob<AppState> for PrivMessageMailerJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let Some(mail) = priv_messages::get_by_id(self.priv_message_id, &state.pool)
            .await
            .map_err(JobError::from)?
        else {
            return Ok(());
        };

        let user = accounts::get_active_user(mail.owner_id, &state.pool)
            .await
            .map_err(JobError::from)?
            .ok_or(JobError::UserNotFound(mail.owner_id))?;

        let to_email = user.email.ok_or(JobError::NoMail(user.user_id))?;
        let settings = state.settings(None);
        let url = paths::mail_url(&state.config, mail.thread_id, mail.priv_message_id);
        let content =
            cf_markdown::render(&mail.body, &settings_markdown_config(&state.config, &settings), Some("mail"), &[]);

        let html = Html {
            username: &user.username,
            sender: &mail.sender_name,
            url: &url,
            content: &content,
        }
        .render()
        .map_err(JobError::from)?;

        let text = Txt {
            username: &user.username,
            sender: &mail.sender_name,
            url: &url,
            content: &mail.body,
        }
        .render()
        .map_err(JobError::from)?;

        state
            .outbox
            .send(Mail {
                to_email,
                to_name: user.username,
                bcc_sender: false,
                subject: format!("neue private Nachricht: „{}“", mail.subject),
                html,
                text,
            })
            .await
            .map_err(JobError::from)?;

        Ok(())
    }
}
