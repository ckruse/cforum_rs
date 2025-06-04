use cf_core::CoreError;
use sqlx::{Acquire, PgConnection, PgExecutor};

use super::{ResizeImageJob, is_scalable};

pub(super) struct NewMedium<'a> {
    pub filename: &'a str,
    pub orig_name: &'a str,
    pub content_type: &'a str,
    pub owner_id: Option<i64>,
}

pub(super) struct Delivery {
    pub medium_id: i64,
    pub content_type: String,
}

pub(super) async fn create(new: &NewMedium<'_>, db: &mut PgConnection) -> Result<i64, CoreError> {
    let mut tx = db.begin().await?;

    let medium_id = sqlx::query_scalar!(
        r#"
        INSERT INTO media (filename, orig_name, content_type, owner_id, created_at, updated_at)
        VALUES ($1, $2, $3, $4::bigint, NOW(), NOW())
        RETURNING medium_id
        "#,
        new.filename,
        new.orig_name,
        new.content_type,
        new.owner_id
    )
    .fetch_one(&mut *tx)
    .await?;

    if is_scalable(new.content_type) {
        ResizeImageJob::enqueue(medium_id, &mut tx).await?;
    }

    tx.commit().await?;

    Ok(medium_id)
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
