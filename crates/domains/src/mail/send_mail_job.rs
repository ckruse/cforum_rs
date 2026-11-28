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

use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::mail::Mail;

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
