use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

use crate::CountResult;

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
