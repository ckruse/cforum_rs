use cf_core::CoreError;
use cf_jobs::EnqueueOpts;
use jiff::Timestamp;
use sqlx::{Connection, PgConnection};

use super::{Thread, create};
use crate::auditing::{self, Act};
use crate::forums::Forum;
use crate::messages::{Message, subtree_ids};
use crate::redirections;
use crate::search::IndexMessageJob;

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

pub async fn move_thread(
    thread: &Thread,
    from: &Forum,
    to: &Forum,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let mut tx = db.begin().await?;

    let moved: Thread = sqlx::query_as("UPDATE threads SET forum_id = $2 WHERE thread_id = $1 RETURNING *")
        .bind(thread.thread_id)
        .bind(to.forum_id)
        .fetch_one(&mut *tx)
        .await?;

    let message_ids = sqlx::query_scalar!(
        "UPDATE messages SET forum_id = $2 WHERE thread_id = $1 RETURNING message_id",
        thread.thread_id,
        to.forum_id
    )
    .fetch_all(&mut *tx)
    .await?;

    let old_path = thread_path(from, thread);
    let new_path = thread_path(to, thread);

    redirections::replace(&old_path, &new_path, &mut tx).await?;

    for message_id in message_ids {
        redirections::replace(&format!("{old_path}/{message_id}"), &format!("{new_path}/{message_id}"), &mut tx)
            .await?;
        cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    auditing::audit(&moved, Act::Move, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    Ok(())
}

pub async fn split_thread(
    thread: &Thread,
    message: &Message,
    subject: &str,
    from: &Forum,
    to: &Forum,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Thread, CoreError> {
    let mut tx = db.begin().await?;

    let message_ids = subtree_ids(message.message_id, &mut tx).await?;
    let new_thread = create::insert_thread(to.forum_id, message.message_id, subject, Timestamp::now(), &mut tx).await?;

    sqlx::query!(
        r#"
        WITH RECURSIVE ancestors AS (
            SELECT parent_id AS message_id FROM messages WHERE message_id = $1 AND parent_id IS NOT NULL
            UNION
            SELECT m.parent_id FROM messages m JOIN ancestors a ON m.message_id = a.message_id
            WHERE m.parent_id IS NOT NULL
        )
        INSERT INTO subscriptions (user_id, message_id)
        SELECT DISTINCT s.user_id, $1
        FROM subscriptions s
        WHERE s.message_id IN (SELECT message_id FROM ancestors)
        ON CONFLICT DO NOTHING
        "#,
        message.message_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        r#"
        UPDATE messages
        SET thread_id = $2,
            forum_id = $3,
            parent_id = CASE WHEN message_id = $4 THEN NULL ELSE parent_id END
        WHERE message_id = ANY($1)
        "#,
        &message_ids,
        new_thread.thread_id,
        to.forum_id,
        message.message_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        "UPDATE threads SET latest_message = (SELECT MAX(created_at) FROM messages WHERE thread_id = $1) WHERE \
         thread_id = $1",
        thread.thread_id
    )
    .execute(&mut *tx)
    .await?;

    let old_path = thread_path(from, thread);
    let new_path = thread_path(to, &new_thread);

    for message_id in message_ids {
        redirections::replace(&format!("{old_path}/{message_id}"), &format!("{new_path}/{message_id}"), &mut tx)
            .await?;
        cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    auditing::audit(&new_thread, Act::Split, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    Ok(new_thread)
}

fn thread_path(forum: &Forum, thread: &Thread) -> String {
    format!("/{}{}", forum.slug, thread.slug)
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
