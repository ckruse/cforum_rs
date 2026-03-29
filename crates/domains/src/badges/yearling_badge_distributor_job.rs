use cf_core::CoreError;
use cf_jobs::{CronJob, Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use super::{get_badge_by_slug, grant_badge};
use crate::AppState;
use crate::effects::Effects;

#[derive(Serialize, Deserialize, Default)]
pub struct YearlingBadgeDistributorJob;

impl Job for YearlingBadgeDistributorJob {
    const NAME: &'static str = "YearlingBadgeDistributorJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for YearlingBadgeDistributorJob {
    const SCHEDULE: &'static str = "0 5 * * *";
}

impl WorkerJob<AppState> for YearlingBadgeDistributorJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await?;

        let Some(yearling) = get_badge_by_slug("yearling", &mut *conn)
            .await
            .map_err(|error| cf_jobs::WorkerError::Retry(error.to_string()))?
        else {
            return Ok(());
        };

        let user_ids = yearling_candidates(yearling.badge_id, &mut *conn)
            .await
            .map_err(|error| cf_jobs::WorkerError::Retry(error.to_string()))?;

        for user_id in user_ids {
            grant_badge(&yearling, user_id, &state.config, &mut conn)
                .await
                .map_err(|error| cf_jobs::WorkerError::Retry(error.to_string()))?;

            Effects::new()
                .user_changed(user_id)
                .counts_changed(user_id)
                .apply(&state)
                .await;
        }

        Ok(())
    }
}

async fn yearling_candidates(badge_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT u.user_id
        FROM users u
        CROSS JOIN LATERAL (
            SELECT EXTRACT(YEAR FROM age(NOW() AT TIME ZONE 'utc', u.created_at))::int AS years
        ) y
        CROSS JOIN LATERAL (
            SELECT make_date(EXTRACT(YEAR FROM u.created_at)::int + y.years - 1, 1, 1)::timestamp AS year_start
        ) c
        WHERE y.years >= 1
          AND NOT EXISTS (
            SELECT 1 FROM badges_users bu
            WHERE bu.user_id = u.user_id
              AND bu.badge_id = $1
              AND bu.created_at >= u.created_at + make_interval(years => y.years)
          )
          AND (
            EXISTS (
              SELECT 1 FROM messages m
              WHERE m.user_id = u.user_id
                AND NOT m.deleted
                AND m.created_at >= c.year_start
                AND m.created_at < c.year_start + interval '1 year'
            )
            OR EXISTS (
              SELECT 1 FROM votes v
              WHERE v.user_id = u.user_id
                AND v.created_at >= c.year_start
                AND v.created_at < c.year_start + interval '1 year'
            )
          )
        ORDER BY u.user_id
        "#,
        badge_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
