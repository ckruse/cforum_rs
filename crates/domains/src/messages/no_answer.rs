use cf_core::CoreError;
use sqlx::{Connection, PgConnection};

use super::{Message, MessageRef, subtree_ids};
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::threads::moderation::forbid_archive_for_root;

pub async fn forbid(
    target: MessageRef<'_>,
    reason: Option<&str>,
    no_archive: bool,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let answer_ids = subtree_ids(message.message_id, &mut tx)
        .await?
        .into_iter()
        .filter(|&id| id != message.message_id)
        .collect::<Vec<_>>();

    let flagged: Message = sqlx::query_as(
        r#"
        UPDATE messages
        SET flags = CASE WHEN $2::text IS NULL THEN flags - 'reason' ELSE jsonb_set(flags, '{reason}', to_jsonb($2::text)) END
                    || '{"no-answer-admin": "yes"}'
        WHERE message_id = $1
        RETURNING *
        "#,
    )
    .bind(message.message_id)
    .bind(reason)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query!(
        r#"UPDATE messages SET flags = (flags - 'reason') || '{"no-answer-admin": "yes"}' WHERE message_id = ANY($1)"#,
        &answer_ids
    )
    .execute(&mut *tx)
    .await?;

    auditing::audit(&flagged, Act::FlagNoAnswer, Some(user_id), &mut tx).await?;

    let archive_effects = forbid_archive_for_root(target, no_archive, user_id, &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new()
        .thread_changed(target.forum, target.thread, &[])
        .merge(archive_effects))
}

pub async fn allow(target: MessageRef<'_>, user_id: i64, db: &mut PgConnection) -> Result<Effects, CoreError> {
    let message = target.message;
    let mut tx = db.begin().await?;

    let subtree = subtree_ids(message.message_id, &mut tx).await?;

    sqlx::query!(
        "UPDATE messages SET flags = flags - 'no-answer-admin' - 'no-answer' WHERE message_id = ANY($1)",
        &subtree
    )
    .execute(&mut *tx)
    .await?;

    let unflagged: Message =
        sqlx::query_as("UPDATE messages SET flags = flags - 'reason' WHERE message_id = $1 RETURNING *")
            .bind(message.message_id)
            .fetch_one(&mut *tx)
            .await?;

    auditing::audit(&unflagged, Act::UnflagNoAnswer, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new().thread_changed(target.forum, target.thread, &[]))
}
