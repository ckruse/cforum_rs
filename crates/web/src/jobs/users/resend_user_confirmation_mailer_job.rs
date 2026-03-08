use askama::Template;
use cf_core::CoreError;
use cf_domains::mail::{Mail, MailError};
use cf_domains::{AppState, accounts, paths};
use cf_jobs::{Job, WorkerJob};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
pub struct ResendUserConfirmationMailerJob {
    pub email: String,
    pub rogue: bool,
}

impl Job for ResendUserConfirmationMailerJob {
    const NAME: &'static str = "ResendUserConfirmationMailerJob";
    const QUEUE: &'static str = "mailers";
}

#[derive(thiserror::Error, Debug)]
enum JobError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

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
            JobError::NoMail(_) | JobError::TemplateError(_) => Self::Permanent(value.to_string()),

            JobError::MailError(_) | JobError::Core(_) => {
                Self::RetryIn(value.to_string(), SignedDuration::from_mins(11))
            }
        }
    }
}

#[derive(Template)]
#[template(path = "registration/confirm_again_mail.html.j2")]
struct Html<'a> {
    username: &'a str,
    url: Option<&'a str>,
    rogue: bool,
    reset_url: &'a str,
    root_url: &'a str,
}

#[derive(Template)]
#[template(path = "registration/confirm_again_mail.txt.j2")]
struct Txt<'a> {
    username: &'a str,
    url: Option<&'a str>,
    rogue: bool,
    reset_url: &'a str,
}

impl WorkerJob<AppState> for ResendUserConfirmationMailerJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let Some(user) = accounts::get_user_by_email(&self.email, &state.pool)
            .await
            .map_err(JobError::from)?
        else {
            return Ok(());
        };

        // rate limited, don't do anything
        if !accounts::rate_limit_confirmation_mail(user.user_id, &state.pool)
            .await
            .map_err(JobError::from)?
        {
            return Ok(());
        }

        let token = if user.is_confirmed() {
            None
        } else {
            accounts::create_confirmation_token(user.user_id, &state.pool)
                .await
                .map_err(JobError::from)?
        };

        let to_email = user.email.ok_or(JobError::NoMail(user.user_id))?;
        let url = token.map(|t| paths::confirm_registration_url(&state.config, &t));
        let reset_url = paths::reset_password_url(&state.config);
        let root_url = paths::root_url(&state.config);

        let html = Html {
            username: &user.username,
            url: url.as_deref(),
            rogue: self.rogue,
            reset_url: &reset_url,
            root_url: &root_url,
        }
        .render()
        .map_err(JobError::from)?;

        let text = Txt {
            username: &user.username,
            url: url.as_deref(),
            rogue: self.rogue,
            reset_url: &reset_url,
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
