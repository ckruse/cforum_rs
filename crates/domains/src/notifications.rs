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
