use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

use crate::groups::PermissionType;

mod stats;
mod stats_job;

pub use stats::{MonthTotals, Period, UserCount, monthly_authors, monthly_totals, oldest_forum_created, period};
pub use stats_job::ForumStatsJob;

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "lowercase")]
pub enum ForumType {
    Blog,
    Forum,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Forum {
    pub forum_id: i64,
    pub slug: String,
    pub short_name: String,
    pub name: String,
    pub description: Option<String>,
    pub keywords: Option<String>,
    pub standard_permission: PermissionType,
    pub position: i32,
    pub active: bool,
    pub visible: bool,
    pub r#type: ForumType,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

pub async fn list_forums(db: impl PgExecutor<'_>) -> Result<Vec<Forum>, CoreError> {
    sqlx::query_as!(Forum, "SELECT * FROM forums")
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}
