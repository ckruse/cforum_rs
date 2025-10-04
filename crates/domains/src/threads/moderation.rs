use cf_core::CoreError;
use sqlx::{Connection, PgConnection};

use super::Thread;
use crate::auditing::{self, Act};

pub async fn stick(thread: &Thread, user_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    update_audited(
        thread,
        "UPDATE threads SET sticky = true WHERE thread_id = $1 RETURNING *",
        Act::Sticky,
        user_id,
        db,
    )
    .await
}

pub async fn unstick(thread: &Thread, user_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    update_audited(
        thread,
        "UPDATE threads SET sticky = false WHERE thread_id = $1 RETURNING *",
        Act::Unsticky,
        user_id,
        db,
    )
    .await
}

pub async fn forbid_archive(thread: &Thread, user_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    update_audited(
        thread,
        r#"UPDATE threads SET flags = flags || '{"no-archive": "yes"}' WHERE thread_id = $1 RETURNING *"#,
        Act::NoArchive,
        user_id,
        db,
    )
    .await
}

pub async fn allow_archive(thread: &Thread, user_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    update_audited(
        thread,
        "UPDATE threads SET flags = flags - 'no-archive' WHERE thread_id = $1 RETURNING *",
        Act::DoArchive,
        user_id,
        db,
    )
    .await
}

async fn update_audited(
    thread: &Thread,
    query: &'static str,
    act: Act,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;

    let updated: Thread = sqlx::query_as(query).bind(thread.thread_id).fetch_one(&mut *tx).await?;

    auditing::audit(&updated, act, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    Ok(())
}
