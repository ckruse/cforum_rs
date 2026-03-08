use cf_domains::AppState;
use cf_domains::mail::Mail;
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct SendMailJob {
    pub mail: Mail,
}

impl Job for SendMailJob {
    const NAME: &'static str = "SendMailJob";
    const QUEUE: &'static str = "mailers";
}

impl WorkerJob<AppState> for SendMailJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        state.outbox.send(self.mail.clone()).await.map_err(|error| {
            let message = format!("error sending mail: {error}");

            if error.is_permanent() {
                cf_jobs::WorkerError::Permanent(message)
            } else {
                cf_jobs::WorkerError::Retry(message)
            }
        })
    }
}
