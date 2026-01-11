use cf_core::CoreError;
use sqlx::PgExecutor;

pub const INACTIVITY_LIMITS: [(i32, i64); 5] = [(5, i64::MAX), (4, 100), (3, 75), (2, 50), (1, 25)];

pub async fn inactivity_candidates(
    years: i32,
    max_messages: i64,
    db: impl PgExecutor<'_>,
) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT u.user_id
        FROM users u
        WHERE
            u.inactivity_notification_sent_at IS NULL
            AND u.active
            AND NOT u.in_deletion
            AND u.email IS NOT NULL
            AND u.email <> ''
            AND EXTRACT(DAY FROM u.created_at) = EXTRACT(DAY FROM NOW() AT TIME ZONE 'utc')
            AND EXTRACT(MONTH FROM u.created_at) = EXTRACT(MONTH FROM NOW() AT TIME ZONE 'utc')
            AND COALESCE(u.last_visit, u.created_at)::date
                <= ((NOW() AT TIME ZONE 'utc') - make_interval(years => $1))::date
            AND (
                SELECT COUNT(*)
                FROM messages m
                WHERE
                    m.user_id = u.user_id
                    AND NOT m.deleted
                    AND m.created_at >= (NOW() AT TIME ZONE 'utc') - interval '5 years'
            ) < $2
        ORDER BY u.user_id
        "#,
        years,
        max_messages
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn mark_inactivity_notified(user_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        "UPDATE users SET inactivity_notification_sent_at = NOW() AT TIME ZONE 'utc' WHERE user_id = $1",
        user_id
    )
    .execute(db)
    .await?;

    Ok(())
}
