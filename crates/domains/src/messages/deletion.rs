use cf_core::CoreError;
use sqlx::{Connection, PgConnection};

use super::jobs::IndexMessageImagesJob;
use super::{Message, MessageRef, subtree_ids};
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::notifications::MESSAGE_NOTIFICATION_TYPES;
use crate::search::IndexMessageJob;
use crate::threads::moderation::forbid_archive_for_root;

pub async fn delete(
    target: MessageRef<'_>,
    reason: Option<&str>,
    no_archive: bool,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let subtree = subtree_ids(message.message_id, &mut tx).await?;
    let answer_ids = subtree
        .iter()
        .copied()
        .filter(|&id| id != message.message_id)
        .collect::<Vec<_>>();

    let deleted: Message = sqlx::query_as(
        r#"
        UPDATE messages
        SET deleted = true,
            flags = CASE WHEN $2::text IS NULL THEN flags - 'reason' ELSE jsonb_set(flags, '{reason}', to_jsonb($2::text)) END
        WHERE message_id = $1
        RETURNING *
        "#,
    )
    .bind(message.message_id)
    .bind(reason)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query!(
        "UPDATE messages SET deleted = true, flags = flags - 'reason' WHERE message_id = ANY($1)",
        &answer_ids
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!("DELETE FROM messages_media WHERE message_id = ANY($1)", &subtree)
        .execute(&mut *tx)
        .await?;

    let notified = sqlx::query_scalar!(
        r#"
        WITH deleted AS (
            DELETE FROM notifications WHERE oid = ANY($1) AND otype = ANY($2) RETURNING recipient_id
        )
        SELECT DISTINCT recipient_id AS "recipient_id!" FROM deleted
        "#,
        &subtree,
        &MESSAGE_NOTIFICATION_TYPES as _
    )
    .fetch_all(&mut *tx)
    .await?;

    auditing::audit(&deleted, Act::Destroy, Some(user_id), &mut tx).await?;

    cf_jobs::enqueue_many(subtree.iter().map(|&message_id| IndexMessageJob { message_id }), &mut tx).await?;

    let archive_effects = forbid_archive_for_root(target, no_archive, user_id, &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new()
        .thread_changed(target.forum, target.thread, &[])
        .unread_changed(target.forum.forum_id)
        .counts_changed_for(notified)
        .merge(archive_effects))
}

pub async fn restore(target: MessageRef<'_>, user_id: i64, db: &mut PgConnection) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let subtree = subtree_ids(message.message_id, &mut tx).await?;

    sqlx::query!("UPDATE messages SET deleted = false, flags = flags - 'reason' WHERE message_id = ANY($1)", &subtree)
        .execute(&mut *tx)
        .await?;

    let restored: Message = sqlx::query_as("SELECT * FROM messages WHERE message_id = $1")
        .bind(message.message_id)
        .fetch_one(&mut *tx)
        .await?;

    auditing::audit(&restored, Act::Restore, Some(user_id), &mut tx).await?;

    cf_jobs::enqueue_many(subtree.iter().map(|&message_id| IndexMessageJob { message_id }), &mut tx).await?;
    cf_jobs::enqueue_many(subtree.iter().map(|&message_id| IndexMessageImagesJob { message_id }), &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new()
        .thread_changed(target.forum, target.thread, &[])
        .unread_changed(target.forum.forum_id))
}
