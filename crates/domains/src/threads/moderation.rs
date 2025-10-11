use cf_core::CoreError;
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection};

use super::Thread;
use crate::auditing::{self, Act};
use crate::forums::Forum;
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
