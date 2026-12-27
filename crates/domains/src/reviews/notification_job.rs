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

use cf_core::{CoreError, time};
use cf_jobs::{CronJob, Job, WorkerJob};
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;

use super::{latest_year, year_bounds};
use crate::abilities::session_access_forum;
use crate::accounts::{SessionUser, get_session_user};
use crate::effects::Effects;
use crate::groups::AccessLevel;
use crate::notifications::{self, ObjectType};
use crate::visibility::{Deleted, Visibility};
use crate::{AppState, paths, profiles};

const MIN_MESSAGES: i64 = 5;

#[derive(Serialize, Deserialize, Default)]
pub struct ReviewNotificationJob;

impl Job for ReviewNotificationJob {
    const NAME: &'static str = "ReviewNotificationJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for ReviewNotificationJob {
    const SCHEDULE: &'static str = "0 10 31 12 *";
}

impl WorkerJob<AppState> for ReviewNotificationJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        notify_users(&state, latest_year(time::today())).await?;
        Ok(())
    }
}

pub async fn notify_users(state: &AppState, year: i16) -> Result<(), CoreError> {
    let Some(bounds) = year_bounds(year) else {
        return Ok(());
    };

    let mut recipients = Vec::new();

    for user_id in candidates(year, bounds, &state.pool).await? {
        let Some(user) = get_session_user(user_id, &state.pool).await? else {
            continue;
        };

        let vis = own_visibility(state, &user);
        let messages = profiles::count_messages(user_id, &vis, Some(bounds), &state.pool).await?;

        if messages >= MIN_MESSAGES {
            recipients.push((user_id, messages));
        }
    }

    let mut tx = state.pool.begin().await?;

    for (user_id, messages) in &recipients {
        notifications::create(
            *user_id,
            &format!("Ihr Forumsjahr {year} ist da: {messages} Beiträge"),
            &paths::user_review_url(&state.config, *user_id, year),
            i64::from(year),
            ObjectType::Review,
            &state.config,
            &mut tx,
        )
        .await?;
    }

    tx.commit().await?;

    Effects::new()
        .counts_changed_for(recipients.into_iter().map(|(user_id, _)| user_id))
        .apply(state)
        .await;

    Ok(())
}

fn own_visibility(state: &AppState, user: &SessionUser) -> Visibility {
    Visibility {
        forum_ids: state
            .forums()
            .iter()
            .filter(|forum| session_access_forum(Some(user), forum, AccessLevel::Read))
            .map(|forum| forum.forum_id)
            .collect(),
        user_id: Some(user.user_id),
        view_all_forum_ids: Vec::new(),
        deleted: Deleted::Hide,
    }
}

async fn candidates(
    year: i16,
    (from, until): (DateTime, DateTime),
    db: impl PgExecutor<'_>,
) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT u.user_id
        FROM users u
        INNER JOIN messages m ON m.user_id = u.user_id
        WHERE u.active
          AND NOT u.in_deletion
          AND NOT m.deleted
          AND m.created_at >= $1
          AND m.created_at < $2
          AND NOT EXISTS (
            SELECT 1 FROM notifications n
            WHERE n.recipient_id = u.user_id AND n.oid = $3 AND n.otype = $4
          )
        GROUP BY u.user_id
        HAVING COUNT(*) >= $5
        ORDER BY u.user_id
        "#,
        from as _,
        until as _,
        i64::from(year),
        ObjectType::Review as _,
        MIN_MESSAGES
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
