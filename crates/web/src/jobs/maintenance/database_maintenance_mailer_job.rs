use askama::Template;
use cf_core::CoreError;
use cf_domains::mail::{Mail, MailError};
use cf_domains::{AppState, accounts};
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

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

    #[error("error sending mail: {0}")]
    MailError(#[from] MailError),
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

            state
                .outbox
                .send(Mail {
                    to_email,
                    to_name: admin.username,
                    bcc_sender: false,
                    subject: "Probleme bei der Datenbank-Wartung".to_owned(),
                    html,
                    text,
                })
                .await
                .map_err(JobError::from)?;
        }

        Ok(())
    }
}
