use cf_core::CoreError;
use sqlx::{Connection, PgConnection};

use super::Message;
use crate::auditing::{self, Act};
use crate::notifications::ObjectType;

const MESSAGE_NOTIFICATIONS: [ObjectType; 3] = [
    ObjectType::MessageAnswer,
    ObjectType::MessageCreate,
    ObjectType::MessageMention,
];

pub async fn delete(
    message: &Message,
    reason: Option<&str>,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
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

    sqlx::query!(
        r#"
        DELETE FROM search_documents
        WHERE reference_id = ANY($1)
          AND search_section_id IN (SELECT search_section_id FROM search_sections WHERE section_type = 'forum')
        "#,
        &subtree
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!("DELETE FROM messages_media WHERE message_id = ANY($1)", &subtree)
        .execute(&mut *tx)
        .await?;

    sqlx::query!(
        "DELETE FROM notifications WHERE oid = ANY($1) AND otype = ANY($2::varchar[])",
        &subtree,
        &MESSAGE_NOTIFICATIONS as _
    )
    .execute(&mut *tx)
    .await?;

    auditing::audit(&deleted, Act::Destroy, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    Ok(())
}

pub async fn restore(message: &Message, user_id: i64, db: &mut PgConnection) -> Result<Vec<i64>, CoreError> {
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

    tx.commit().await?;

    Ok(subtree)
}

async fn subtree_ids(message_id: i64, db: &mut PgConnection) -> Result<Vec<i64>, CoreError> {
    let ids = sqlx::query_scalar!(
        r#"
        WITH RECURSIVE subtree AS (
            SELECT message_id FROM messages WHERE message_id = $1
            UNION ALL
            SELECT m.message_id FROM messages m JOIN subtree s ON m.parent_id = s.message_id
        )
        SELECT message_id AS "message_id!" FROM subtree
        "#,
        message_id
    )
    .fetch_all(db)
    .await?;

    Ok(ids)
}
