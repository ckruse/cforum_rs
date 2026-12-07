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
use crate::{AppState, accounts, paths};

#[derive(Serialize, Deserialize)]
pub struct EmailChangeNoticeMailerJob {
    pub user_id: i64,
    pub email: String,
    pub new_email: String,
}

impl Job for EmailChangeNoticeMailerJob {
    const NAME: &'static str = "EmailChangeNoticeMailerJob";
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

    #[error("error sending mail: {0}")]
    MailError(#[from] MailError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        match value {
            JobError::MailError(ref error) if error.is_permanent() => Self::Permanent(value.to_string()),
            JobError::UserNotFound(_) | JobError::TemplateError(_) => Self::Permanent(value.to_string()),
            _ => Self::Retry(value.to_string()),
        }
    }
}

#[derive(Template)]
#[template(path = "users/email_change_notice_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    new_email: &'a str,
    url: &'a str,
}

#[derive(Template)]
#[template(path = "users/email_change_notice_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    new_email: &'a str,
    url: &'a str,
}

fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((local, domain)) => {
            let first = local.chars().next().map(String::from).unwrap_or_default();
            format!("{first}…@{domain}")
        }

        None => "…".to_owned(),
    }
}

impl WorkerJob<AppState> for EmailChangeNoticeMailerJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let user = accounts::get_active_user(self.user_id, &state.pool)
            .await
            .map_err(JobError::from)?
            .ok_or(JobError::UserNotFound(self.user_id))?;

        let new_email = mask_email(&self.new_email);
        let url = paths::edit_user_url(&state.config, user.user_id);

        let html = Html {
            username: &user.username,
            new_email: &new_email,
            url: &url,
        }
        .render()
        .map_err(JobError::from)?;

        let text = Txt {
            username: &user.username,
            new_email: &new_email,
            url: &url,
        }
        .render()
        .map_err(JobError::from)?;

        state
            .outbox
            .send(Mail {
                to_email: self.email.clone(),
                to_name: user.username,
                bcc_sender: false,
                subject: "Für Ihr Benutzerkonto wurde eine neue E-Mail-Adresse angegeben".to_owned(),
                html,
                text,
            })
            .await
            .map_err(JobError::from)?;

        Ok(())
    }
}
