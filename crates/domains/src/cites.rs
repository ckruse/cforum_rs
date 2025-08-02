use std::sync::Arc;

use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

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

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CiteVote {
    pub cite_vote_id: i64,
    pub cite_id: i64,
    pub user_id: i64,
    pub vote_type: Option<i32>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Debug)]
pub struct CitePage {
    pub cites: Vec<Cite>,
    pub total: i64,
    pub pages: i64,
    pub per_page: i64,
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
