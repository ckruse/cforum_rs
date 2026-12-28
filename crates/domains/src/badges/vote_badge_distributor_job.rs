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

use cf_core::CoreError;
use cf_core::config::Config;
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};

use super::answer_badges::grant_answer_badges;
use super::score_badge_distributor_job::grant_badges_by_score;
use super::{badge_count, get_badge_by_slug, grant_badge, grant_once, lock_users};
use crate::AppState;
use crate::effects::Effects;
use crate::messages::votes::VoteType;

const VOTER_BADGE_LIMITS: [i64; 7] = [100, 250, 500, 1000, 2500, 5000, 10_000];

const SCORED_BADGES: [(i32, &str); 5] = [
    (1, "donee"),
    (5, "nice_answer"),
    (10, "good_answer"),
    (15, "great_answer"),
    (20, "superb_answer"),
];

const CONTROVERSE_LIMIT: i32 = 5;

#[derive(Serialize, Deserialize)]
pub struct VoteBadgeDistributorJob {
    pub vote_id: i64,
}

impl Job for VoteBadgeDistributorJob {
    const NAME: &'static str = "VoteBadgeDistributorJob";
    const QUEUE: &'static str = "default";
}

impl WorkerJob<AppState> for VoteBadgeDistributorJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let mut conn = state.pool.acquire().await?;
        let users = distribute(self.vote_id, &state.config, &mut conn).await?;

        users
            .into_iter()
            .fold(Effects::new(), |effects, user_id| effects.user_changed(user_id).counts_changed(user_id))
            .apply(&state)
            .await;

        Ok(())
    }
}

struct Vote {
    user_id: i64,
    message_id: i64,
    vtype: VoteType,
    author_id: Option<i64>,
    upvotes: i32,
    downvotes: i32,
}

async fn distribute(vote_id: i64, config: &Config, db: &mut PgConnection) -> Result<Vec<i64>, CoreError> {
    let mut tx = db.begin().await?;

    let vote = sqlx::query_as!(
        Vote,
        r#"
        SELECT v.user_id, v.message_id, v.vtype AS "vtype: VoteType", m.user_id AS author_id, m.upvotes, m.downvotes
        FROM votes v
        JOIN messages m USING (message_id)
        WHERE v.vote_id = $1
        "#,
        vote_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(vote) = vote else {
        return Ok(Vec::new());
    };

    let locked = [Some(vote.user_id), vote.author_id]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    lock_users(&locked, &mut tx).await?;

    let mut users = Vec::new();

    if grant_voter_badges(&vote, config, &mut tx).await? {
        users.push(vote.user_id);
    }

    if let Some(author_id) = vote.author_id {
        let scored = grant_scored_badges(author_id, vote.upvotes - vote.downvotes, config, &mut tx).await?;
        let controverse = grant_controverse_badge(&vote, author_id, config, &mut tx).await?;
        let by_score = grant_badges_by_score(author_id, config, &mut tx).await?;
        let by_answer = grant_answer_badges(vote.message_id, config, &mut tx).await?.is_some();

        if scored || controverse || by_score || by_answer {
            users.push(author_id);
        }
    }

    tx.commit().await?;

    Ok(users)
}

async fn grant_voter_badges(vote: &Vote, config: &Config, db: &mut PgConnection) -> Result<bool, CoreError> {
    let slug = match vote.vtype {
        VoteType::Up => "enthusiast",
        VoteType::Down => "critic",
    };

    let mut granted = grant_once(slug, vote.user_id, config, db).await?;

    let Some(voter) = get_badge_by_slug("voter", &mut *db).await? else {
        return Ok(granted);
    };

    let votes = sqlx::query_scalar!(r#"SELECT COUNT(*) AS "count!" FROM votes WHERE user_id = $1"#, vote.user_id)
        .fetch_one(&mut *db)
        .await?;
    let deserved = VOTER_BADGE_LIMITS.iter().filter(|&&limit| votes >= limit).count() as i64;
    let owned = badge_count(vote.user_id, voter.badge_id, &mut *db).await?;

    for _ in owned..deserved {
        grant_badge(&voter, vote.user_id, config, db).await?;
        granted = true;
    }

    Ok(granted)
}

async fn grant_scored_badges(
    author_id: i64,
    score: i32,
    config: &Config,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    let mut granted = false;

    for (needed, slug) in SCORED_BADGES {
        if score >= needed && grant_once(slug, author_id, config, db).await? {
            granted = true;
        }
    }

    Ok(granted)
}

async fn grant_controverse_badge(
    vote: &Vote,
    author_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    if vote.upvotes < CONTROVERSE_LIMIT || vote.downvotes < CONTROVERSE_LIMIT {
        return Ok(false);
    }

    grant_once("controverse", author_id, config, db).await
}
