use askama::Template;
use cf_core::CoreError;
use cf_domains::mail::Mail;
use cf_domains::{AppState, accounts};
use cf_jobs::{EnqueueOpts, Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::jobs::SendMailJob;

#[derive(Serialize, Deserialize)]
pub struct InactivityNotificationErrorMailerJob {
    pub username: String,
    pub email: String,
    pub error: String,
}

impl Job for InactivityNotificationErrorMailerJob {
    const NAME: &'static str = "InactivityNotificationErrorMailerJob";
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
#[template(path = "users/inactivity_error_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    user: &'a str,
    email: &'a str,
    error: &'a str,
}

#[derive(Template)]
#[template(path = "users/inactivity_error_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    user: &'a str,
    email: &'a str,
    error: &'a str,
}

impl WorkerJob<AppState> for InactivityNotificationErrorMailerJob {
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
                user: &self.username,
                email: &self.email,
                error: &self.error,
            }
            .render()
            .map_err(JobError::from)?;

            let text = Txt {
                username: &admin.username,
                user: &self.username,
                email: &self.email,
                error: &self.error,
            }
            .render()
            .map_err(JobError::from)?;

            let mail = Mail {
                to_email,
                to_name: admin.username,
                bcc_sender: false,
                subject: "Fehler beim Versenden der Inaktivitätswarnung".to_owned(),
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
