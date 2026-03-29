use cf_core::CoreError;
use cf_core::config::Config;
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};

use super::{Badge, grant_badge};
use crate::AppState;
use crate::effects::Effects;

#[derive(Serialize, Deserialize)]
pub struct ScoreBadgeDistributorJob {
    pub user_id: i64,
}

impl Job for ScoreBadgeDistributorJob {
    const NAME: &'static str = "ScoreBadgeDistributorJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for ScoreBadgeDistributorJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await?;
        let granted = distribute(self.user_id, &state.config, &mut conn)
            .await
            .map_err(|error| cf_jobs::WorkerError::Retry(error.to_string()))?;

        if granted {
            Effects::new()
                .user_changed(self.user_id)
                .counts_changed(self.user_id)
                .apply(&state)
                .await;
        }

        Ok(())
    }
}

async fn distribute(user_id: i64, config: &Config, db: &mut PgConnection) -> Result<bool, CoreError> {
    let mut tx = db.begin().await?;
    let granted = grant_badges_by_score(user_id, config, &mut tx).await?;
    tx.commit().await?;

    Ok(granted)
}

pub(super) async fn grant_badges_by_score(
    user_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    sqlx::query!("SELECT 1 AS locked FROM users WHERE user_id = $1 FOR UPDATE", user_id)
        .fetch_optional(&mut *db)
        .await?;

    let badges = sqlx::query_as!(
        Badge,
        r#"
        SELECT b.*
        FROM badges b
        WHERE b.score_needed <= (SELECT score FROM users WHERE user_id = $1)
          AND NOT EXISTS (SELECT 1 FROM badges_users bu WHERE bu.badge_id = b.badge_id AND bu.user_id = $1)
        ORDER BY b.badge_id
        "#,
        user_id
    )
    .fetch_all(&mut *db)
    .await?;

    for badge in &badges {
        grant_badge(badge, user_id, config, db).await?;
    }

    Ok(!badges.is_empty())
}
