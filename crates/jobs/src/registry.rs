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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sqlx::PgPool;

use crate::cron::{CronJob, CronRegistry};
use crate::pruner::PruneConfig;
use crate::{JobError, JobRegistry, WorkerHandle, WorkerJob, spawn_workers};

#[cfg(test)]
mod tests;

const DEFAULT_WORKERS: usize = 1;

#[must_use = "a registry does nothing until `start` is called"]
pub struct Registry<Ctx> {
    pool: PgPool,
    ctx: Ctx,
    jobs: JobRegistry<Ctx>,
    cron: CronRegistry,
    queues: HashSet<&'static str>,
    workers: HashMap<&'static str, usize>,
    prune: Option<PruneConfig>,
}

impl<Ctx: Clone + Send + Sync + 'static> Registry<Ctx> {
    pub fn new(pool: PgPool, ctx: Ctx) -> Self {
        Self {
            pool,
            ctx,
            jobs: JobRegistry::new(),
            cron: CronRegistry::new(),
            queues: HashSet::new(),
            workers: HashMap::new(),
            prune: None,
        }
    }

    pub fn register<J: WorkerJob<Ctx>>(mut self) -> Self {
        self.jobs.register::<J>();
        self.queues.insert(J::QUEUE);
        self
    }

    pub fn register_cron<C: CronJob + WorkerJob<Ctx>>(mut self) -> Self {
        self.cron.register::<C, Ctx>(&mut self.jobs);
        self.queues.insert(C::QUEUE);
        self
    }

    pub fn queue(mut self, name: &'static str, workers: usize) -> Self {
        assert!(workers > 0, "queue {name} needs at least one worker");
        self.workers.insert(name, workers);
        self
    }

    pub fn timezone(mut self, timezone: &str) -> Result<Self, JobError> {
        self.cron.set_timezone(timezone)?;
        Ok(self)
    }

    pub fn prune(mut self, config: PruneConfig) -> Self {
        self.prune = Some(config);
        self
    }

    pub async fn start(self) -> Result<WorkerHandle, JobError> {
        for queue in self.workers.keys().filter(|queue| !self.queues.contains(*queue)) {
            tracing::warn!(queue, "jobs: queue has workers configured but no registered jobs");
        }

        let queues = self.resolve_queues();
        let handle = spawn_workers(self.ctx, Arc::new(self.jobs), &queues, self.pool.clone()).await?;

        handle.spawn_scheduler(self.pool.clone(), Arc::new(self.cron));

        if let Some(config) = self.prune {
            handle.spawn_pruner(self.pool, config);
        }

        Ok(handle)
    }

    fn resolve_queues(&self) -> Vec<(&'static str, usize)> {
        let names: HashSet<&'static str> = self.queues.iter().chain(self.workers.keys()).copied().collect();

        let mut queues: Vec<(&'static str, usize)> = names
            .into_iter()
            .map(|queue| (queue, self.workers.get(queue).copied().unwrap_or(DEFAULT_WORKERS)))
            .collect();

        queues.sort_unstable();
        queues
    }
}
