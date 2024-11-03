use cf_core::CoreError;
use jiff_sqlx::DateTime;
use sqlx::PgExecutor;

use crate::CountResult;

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct PrivMessage {
    pub priv_message_id: i64,
    pub thread_id: i64,

    pub sender_name: String,
    pub sender_id: Option<i64>,

    pub recipient_id: Option<i64>,
    pub recipient_name: String,

    pub owner_id: i64,

    pub is_read: bool,

    pub subject: String,
    pub body: String,

    pub created_at: DateTime,
    pub updated_at: DateTime,
}

pub async fn count_mails(user_id: i64, db: impl PgExecutor<'_>) -> Result<CountResult, CoreError> {
    sqlx::query_as!(
        CountResult,
        r#"
        SELECT
            COUNT(*) FILTER(WHERE is_read = false) AS "unread!",
            COUNT(*) FILTER(WHERE is_read = true) AS "read!"
        FROM priv_messages
        WHERE owner_id = $1
        "#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}
