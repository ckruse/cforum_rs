use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

use crate::CountResult;
use crate::settings::Notify;

const MAX_SUBJECT_LENGTH: usize = 250;

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar")]
pub enum ObjectType {
    #[sqlx(rename = "message:create-activity")]
    MessageCreate,
    #[sqlx(rename = "message:create-answer")]
    MessageAnswer,
    #[sqlx(rename = "message:mention")]
    MessageMention,
    #[sqlx(rename = "cite:create")]
    CiteCreate,
    #[sqlx(rename = "cite:destroy")]
    CiteDestroy,
    #[sqlx(rename = "badge")]
    Badge,
    #[sqlx(rename = "mails:create")]
    MailCreate,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Notification {
    pub notification_id: i64,
    pub recipient_id: i64,

    pub subject: String,
    pub description: Option<String>,

    pub is_read: bool,
    pub path: String,
    pub icon: Option<String>,

    pub oid: i64,
    pub otype: ObjectType,

    pub created_at: DateTime,
    pub updated_at: DateTime,
}

pub async fn count_notifications(user_id: i64, db: impl PgExecutor<'_>) -> Result<CountResult, CoreError> {
    sqlx::query_as!(
        CountResult,
        r#"
        SELECT
            COUNT(*) FILTER(WHERE is_read = false) AS "unread!",
            COUNT(*) FILTER(WHERE is_read = true) AS "read!"
        FROM notifications
        WHERE
            recipient_id = $1
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn delete_for_objects(
    user_id: i64,
    oids: &[i64],
    otypes: &[ObjectType],
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    if oids.is_empty() || otypes.is_empty() {
        return Ok(0);
    }

    let result = sqlx::query!(
        "DELETE FROM notifications WHERE recipient_id = $1 AND oid = ANY($2) AND otype = ANY($3::varchar[])",
        user_id,
        oids,
        otypes as _
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn create(
    recipient_id: i64,
    subject: &str,
    path: &str,
    oid: i64,
    otype: ObjectType,
    db: impl PgExecutor<'_>,
) -> Result<i64, CoreError> {
    let subject = subject.chars().take(MAX_SUBJECT_LENGTH).collect::<String>();

    sqlx::query_scalar!(
        r#"
        INSERT INTO notifications (recipient_id, subject, path, oid, otype, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING notification_id
        "#,
        recipient_id,
        subject,
        path,
        oid,
        otype as _
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn new_thread_watchers(db: impl PgExecutor<'_>) -> Result<Vec<(i64, Notify)>, CoreError> {
    let watchers = sqlx::query!(
        r#"
        SELECT user_id AS "user_id!", options
        FROM settings
        WHERE user_id IS NOT NULL AND options->>'notify_on_new_thread' IN ('yes', 'email')
        ORDER BY user_id
        "#
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .filter_map(|row| Some((row.user_id, row.options.0.notify_on_new_thread?)))
    .collect();

    Ok(watchers)
}

pub async fn subscribers(message_ids: &[i64], db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT DISTINCT user_id::bigint AS "user_id!"
        FROM subscriptions
        WHERE message_id = ANY($1::bigint[])
        ORDER BY 1
        "#,
        message_ids
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}
