use cf_core::CoreError;
use cf_core::config::Config;
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection};

use super::{Badge, badge_count, get_badge_by_slug, grant_badge};
use crate::AppState;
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
        let users = distribute(self.vote_id, &state.config, &mut conn)
            .await
            .map_err(|error| cf_jobs::WorkerError::Retry(error.to_string()))?;

        for user_id in users {
            state.users.invalidate(&user_id).await;
        }

        Ok(())
    }
}

struct Vote {
    user_id: i64,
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
        SELECT v.user_id, v.vtype AS "vtype: VoteType", m.user_id AS author_id, m.upvotes, m.downvotes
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

    let mut users = Vec::new();

    if grant_voter_badges(&vote, config, &mut tx).await? {
        users.push(vote.user_id);
    }

    if let Some(author_id) = vote.author_id {
        let scored = grant_scored_badges(author_id, vote.upvotes - vote.downvotes, config, &mut tx).await?;
        let controverse = grant_controverse_badge(&vote, author_id, config, &mut tx).await?;
        let by_score = grant_badges_by_score(author_id, config, &mut tx).await?;

        if scored || controverse || by_score {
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

async fn grant_badges_by_score(author_id: i64, config: &Config, db: &mut PgConnection) -> Result<bool, CoreError> {
    let badges = sqlx::query_as!(
        Badge,
        r#"
        SELECT b.*
        FROM badges b
        WHERE b.score_needed <= (SELECT score FROM users WHERE user_id = $1)
          AND NOT EXISTS (SELECT 1 FROM badges_users bu WHERE bu.badge_id = b.badge_id AND bu.user_id = $1)
        ORDER BY b.badge_id
        "#,
        author_id
    )
    .fetch_all(&mut *db)
    .await?;

    for badge in &badges {
        grant_badge(badge, author_id, config, db).await?;
    }

    Ok(!badges.is_empty())
}

async fn grant_once(slug: &str, user_id: i64, config: &Config, db: &mut PgConnection) -> Result<bool, CoreError> {
    let Some(badge) = get_badge_by_slug(slug, &mut *db).await? else {
        return Ok(false);
    };

    if badge_count(user_id, badge.badge_id, &mut *db).await? > 0 {
        return Ok(false);
    }

    grant_badge(&badge, user_id, config, db).await?;

    Ok(true)
}
