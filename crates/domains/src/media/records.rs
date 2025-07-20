use cf_core::CoreError;
use jiff_sqlx::DateTime;
use serde::Serialize;
use sqlx::{Acquire, PgConnection, PgExecutor};

use super::{ResizeImageJob, is_scalable};
use crate::auditing::{self, Act, Auditable};

pub(super) struct NewMedium<'a> {
    pub filename: &'a str,
    pub orig_name: &'a str,
    pub content_type: &'a str,
    pub owner_id: Option<i64>,
}

#[derive(Serialize)]
pub(super) struct Medium {
    pub medium_id: i64,
    pub filename: String,
    pub orig_name: String,
    pub content_type: String,
    pub owner_id: Option<i64>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

impl Auditable for Medium {
    const RELATION: &'static str = "media";

    fn audit_id(&self) -> i64 {
        self.medium_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

pub(super) struct Delivery {
    pub medium_id: i64,
    pub content_type: String,
}

pub(super) async fn create(new: &NewMedium<'_>, db: &mut PgConnection) -> Result<i64, CoreError> {
    let mut tx = db.begin().await?;

    let medium = sqlx::query_as!(
        Medium,
        r#"
        INSERT INTO media (filename, orig_name, content_type, owner_id, created_at, updated_at)
        VALUES ($1, $2, $3, $4::bigint, NOW(), NOW())
        RETURNING medium_id, filename, orig_name, content_type, owner_id::bigint AS "owner_id?", created_at, updated_at
        "#,
        new.filename,
        new.orig_name,
        new.content_type,
        new.owner_id
    )
    .fetch_one(&mut *tx)
    .await?;

    if is_scalable(new.content_type) {
        ResizeImageJob::enqueue(medium.medium_id, &mut tx).await?;
    }

    auditing::audit(&medium, Act::Create, new.owner_id, &mut tx).await?;

    tx.commit().await?;

    Ok(medium.medium_id)
}

pub(super) async fn delivery(filename: &str, db: impl PgExecutor<'_>) -> Result<Option<Delivery>, CoreError> {
    sqlx::query_as!(Delivery, "SELECT medium_id, content_type FROM media WHERE filename = $1", filename)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub(super) async fn filename(medium_id: i64, db: impl PgExecutor<'_>) -> Result<Option<String>, CoreError> {
    sqlx::query_scalar!("SELECT filename FROM media WHERE medium_id = $1", medium_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub(super) async fn recent_guest_uploads(db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    let count = sqlx::query_scalar!(
        r#"
        SELECT COUNT(*) AS "count!"
        FROM media
        WHERE owner_id IS NULL AND created_at > NOW() - INTERVAL '1 hour'
        "#
    )
    .fetch_one(db)
    .await?;

    Ok(count)
}
