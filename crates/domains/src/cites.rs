use std::sync::Arc;

use cf_core::CoreError;
use jiff_sqlx::DateTime;
use serde::Deserialize;
use sqlx::{Acquire, PgConnection, PgExecutor};

use crate::accounts::Author;
use crate::messages::MessageWithThread;
use crate::profiles::MonthCount;

mod query;

pub use query::CiteQuery;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Cite {
    pub cite_id: i64,
    pub old_id: Option<i32>,
    pub user_id: Option<i64>,
    pub message_id: Option<i64>,
    pub url: String,
    pub author: String,

    pub creator: Option<String>,
    pub creator_user_id: Option<i64>,

    pub cite: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub cite_date: DateTime,
    pub archived: bool,

    #[sqlx(skip)]
    pub user: Option<Arc<Author>>,
    #[sqlx(skip)]
    pub creator_user: Option<Arc<Author>>,
    #[sqlx(skip)]
    pub message: Option<Arc<MessageWithThread>>,
    #[sqlx(skip)]
    pub votes: Vec<CiteVote>,
}

impl Cite {
    pub fn upvotes(&self) -> i64 {
        self.count_votes(CiteVoteType::Up)
    }

    pub fn downvotes(&self) -> i64 {
        self.count_votes(CiteVoteType::Down)
    }

    pub fn vote_of(&self, user_id: i64) -> Option<CiteVoteType> {
        self.votes
            .iter()
            .find(|v| v.user_id == user_id)
            .and_then(|v| v.vote_type)
    }

    fn count_votes(&self, vote_type: CiteVoteType) -> i64 {
        self.votes.iter().filter(|v| v.vote_type == Some(vote_type)).count() as i64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[repr(i32)]
pub enum CiteVoteType {
    Down = 0,
    Up = 1,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CiteVote {
    pub cite_vote_id: i64,
    pub cite_id: i64,
    pub user_id: i64,
    pub vote_type: Option<CiteVoteType>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

pub const DEFAULT_CITES_LIMIT: i64 = 50;

#[derive(Debug)]
pub struct CitePage {
    pub cites: Vec<Cite>,
    pub total: i64,
    pub pages: i64,
    pub per_page: i64,
}

pub async fn vote(cite_id: i64, user_id: i64, vote_type: CiteVoteType, db: &mut PgConnection) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;

    let previous = sqlx::query_scalar!(
        "DELETE FROM cites_votes WHERE cite_id = $1 AND user_id = $2 RETURNING vote_type",
        cite_id,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .flatten();

    if previous != Some(vote_type) {
        sqlx::query!(
            r#"
            INSERT INTO cites_votes (cite_id, user_id, vote_type, created_at, updated_at)
            VALUES ($1, $2, $3, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
            "#,
            cite_id,
            user_id,
            vote_type as CiteVoteType
        )
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    Ok(())
}

pub async fn monthly_counts(months: i32, db: impl PgExecutor<'_>) -> Result<Vec<MonthCount>, CoreError> {
    sqlx::query_as!(
        MonthCount,
        r#"
        SELECT EXTRACT(YEAR FROM month)::int AS "year!", EXTRACT(MONTH FROM month)::int AS "month!", count AS "count!"
        FROM (
            SELECT date_trunc('month', c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin') AS month, COUNT(*) AS count
            FROM cites c
            WHERE
                c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'Europe/Berlin' >= date_trunc('month', now() AT TIME ZONE 'Europe/Berlin') - make_interval(months => $1 - 1)
            GROUP BY 1
        ) months
        ORDER BY month
        "#,
        months
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
