use cf_core::CoreError;
use sqlx::PgExecutor;

use crate::profiles::MonthCount;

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
