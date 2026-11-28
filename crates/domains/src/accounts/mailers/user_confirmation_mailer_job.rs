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
pub struct UserConfirmationMailerJob {
    pub user_id: i64,
}

impl Job for UserConfirmationMailerJob {
    const NAME: &'static str = "UserConfirmationMailerJob";
    const QUEUE: &'static str = "mailers";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("user #{0} not found")]
    UserNotFound(i64),

    #[error("could not create confirmation token")]
    NoToken,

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
            JobError::NoMail(_) | JobError::UserNotFound(_) | JobError::TemplateError(_) | JobError::NoToken => {
                Self::Permanent(value.to_string())
            }
            _ => Self::Retry(value.to_string()),
        }
    }
}

#[derive(Template)]
#[template(path = "registration/confirmation_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    url: &'a str,
}

#[derive(Template)]
#[template(path = "registration/confirmation_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    url: &'a str,
}

impl WorkerJob<AppState> for UserConfirmationMailerJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let user = accounts::get_active_user(self.user_id, &state.pool)
            .await
            .map_err(JobError::from)?
            .ok_or(JobError::UserNotFound(self.user_id))?;

        let token = accounts::create_confirmation_token(user.user_id, &state.pool)
            .await
            .map_err(JobError::from)?;

        let Some(token) = token else {
            return Err(JobError::NoToken.into());
        };

        let to_email = user.email.ok_or(JobError::NoMail(self.user_id))?;
        let url = paths::confirm_registration_url(&state.config, &token);

        let html = Html {
            username: &user.username,
            url: &url,
        }
        .render()
        .map_err(JobError::from)?;

        let text = Txt {
            username: &user.username,
            url: &url,
        }
        .render()
        .map_err(JobError::from)?;

        state
            .outbox
            .send(Mail {
                to_email,
                to_name: user.username,
                bcc_sender: false,
                subject: "Ihr Link, um das Benutzerkonto zu bestätigen".to_owned(),
                html,
                text,
            })
            .await
            .map_err(JobError::from)?;

        Ok(())
    }
}
