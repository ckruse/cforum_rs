use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

#[derive(Debug, Clone, Copy)]
pub struct Overview {
    pub users: i64,
    pub unconfirmed_users: i64,
    pub badges: i64,
    pub images: i64,
    pub forums: i64,
    pub groups: i64,
    pub search_sections: i64,
    pub redirections: i64,
    pub advent_years: i64,
    pub audit_today: i64,
    pub jobs_waiting: i64,
    pub jobs_failed: i64,
}

pub async fn overview(today: DateTime, db: impl PgExecutor<'_>) -> Result<Overview, CoreError> {
    let overview = sqlx::query_as!(
        Overview,
        r#"
        SELECT (SELECT COUNT(*) FROM users) AS "users!",
               (SELECT COUNT(*) FROM users WHERE confirmed_at IS NULL) AS "unconfirmed_users!",
               (SELECT COUNT(*) FROM badges) AS "badges!",
               (SELECT COUNT(*) FROM media) AS "images!",
               (SELECT COUNT(*) FROM forums WHERE NOT in_deletion) AS "forums!",
               (SELECT COUNT(*) FROM groups) AS "groups!",
               (SELECT COUNT(*) FROM search_sections WHERE NOT in_deletion) AS "search_sections!",
               (SELECT COUNT(*) FROM redirections) AS "redirections!",
               (SELECT COUNT(DISTINCT EXTRACT(YEAR FROM date)) FROM advent_calendar_days) AS "advent_years!",
               (SELECT COUNT(*) FROM auditing WHERE created_at >= $1) AS "audit_today!",
               (SELECT COUNT(*) FROM jobs WHERE status IN ('pending', 'running')) AS "jobs_waiting!",
               (SELECT COUNT(*) FROM jobs WHERE status = 'failed') AS "jobs_failed!"
        "#,
        today as DateTime
    )
    .fetch_one(db)
    .await?;

    Ok(overview)
}
