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

use pretty_assertions::assert_eq;
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgPoolOptions;

use super::*;
use crate::{Job, Model, WorkerError};

#[derive(Serialize, Deserialize)]
struct MailJob;

impl Job for MailJob {
    const NAME: &'static str = "MailJob";
    const QUEUE: &'static str = "mailers";
}

impl WorkerJob<()> for MailJob {
    async fn execute(&self, _ctx: (), _job: &Model) -> Result<(), WorkerError> {
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct DefaultJob;

impl Job for DefaultJob {
    const NAME: &'static str = "DefaultJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<()> for DefaultJob {
    async fn execute(&self, _ctx: (), _job: &Model) -> Result<(), WorkerError> {
        Ok(())
    }
}

#[tokio::test]
async fn resolve_queues_merges_jobs_and_worker_config() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();

    let registry = Registry::new(pool, ())
        .register::<MailJob>()
        .register::<DefaultJob>()
        .queue("default", 4)
        .queue("idle", 2);

    assert_eq!(vec![("default", 4), ("idle", 2), ("mailers", 1)], registry.resolve_queues());
}
