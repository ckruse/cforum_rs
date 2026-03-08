use askama::Template;
use cf_core::CoreError;
use cf_domains::mail::{Mail, MailError};
use cf_domains::{AppState, accounts, paths, priv_messages};
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::views::message::settings_markdown_config;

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
