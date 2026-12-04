/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use cf_core::CoreError;
use cf_jobs::EnqueueOpts;
use jiff::Timestamp;
use sqlx::{Connection, PgConnection};

use super::{Thread, create, lock_open_thread_exclusive};
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::forums::Forum;
use crate::messages::create::NewMessage;
use crate::messages::jobs::NotifyThreadMovedJob;
use crate::messages::update::{self, Editor, UpdateOptions};
use crate::messages::{Message, MessageRef, subtree_ids};
use crate::redirections;
use crate::search::IndexMessageJob;
use crate::tags::ResolvedTags;

pub async fn stick(forum: &Forum, thread: &Thread, user_id: i64, db: &mut PgConnection) -> Result<Effects, CoreError> {
    update_audited(
        forum,
        thread,
        "UPDATE threads SET sticky = true WHERE thread_id = $1 RETURNING *",
        Act::Sticky,
        user_id,
        db,
    )
    .await
}

pub async fn unstick(
    forum: &Forum,
    thread: &Thread,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    update_audited(
        forum,
        thread,
        "UPDATE threads SET sticky = false WHERE thread_id = $1 RETURNING *",
        Act::Unsticky,
        user_id,
        db,
    )
    .await
}

pub async fn forbid_archive(
    forum: &Forum,
    thread: &Thread,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    update_audited(
        forum,
        thread,
        r#"UPDATE threads SET flags = flags || '{"no-archive": "yes"}' WHERE thread_id = $1 RETURNING *"#,
        Act::NoArchive,
        user_id,
        db,
    )
    .await
}

pub fn offers_no_archive(thread: &Thread, message: &Message) -> bool {
    message.parent_id.is_none() && !thread.archived && !thread.flags.no_archive
}

pub(crate) async fn forbid_archive_for_root(
    target: MessageRef<'_>,
    no_archive: bool,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    if !no_archive || !offers_no_archive(target.thread, target.message) {
        return Ok(Effects::new());
    }

    forbid_archive(target.forum, target.thread, user_id, db).await
}

pub async fn allow_archive(
    forum: &Forum,
    thread: &Thread,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    update_audited(
        forum,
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
) -> Result<Effects, CoreError> {
    let mut tx = db.begin().await?;
    lock_thread_messages(thread.thread_id, &mut tx).await?;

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

    for message_id in &message_ids {
        redirections::replace(&format!("{old_path}/{message_id}"), &format!("{new_path}/{message_id}"), &mut tx)
            .await?;
    }

    cf_jobs::enqueue_many(message_ids.iter().map(|&message_id| IndexMessageJob { message_id }), &mut tx).await?;

    auditing::audit(&moved, Act::Move, Some(user_id), &mut tx).await?;

    let notify = NotifyThreadMovedJob {
        message_id: thread.message_id,
        from_forum_id: from.forum_id,
        actor_id: user_id,
    };

    cf_jobs::enqueue(notify, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new()
        .thread_visibility_changed(from, thread, &[])
        .thread_visibility_changed(to, thread, &[])
        .unread_changed(from.forum_id)
        .unread_changed(to.forum_id))
}

pub async fn split_thread(
    thread: &Thread,
    message: &Message,
    subject: &str,
    from: &Forum,
    to: &Forum,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<(Thread, Effects), CoreError> {
    let mut tx = db.begin().await?;
    lock_open_thread_exclusive(thread.thread_id, &mut tx).await?;
    lock_thread_messages(thread.thread_id, &mut tx).await?;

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

    let old_path = thread_path(from, thread);
    let new_path = thread_path(to, &new_thread);

    for message_id in &message_ids {
        redirections::replace(&format!("{old_path}/{message_id}"), &format!("{new_path}/{message_id}"), &mut tx)
            .await?;
    }

    cf_jobs::enqueue_many(message_ids.iter().map(|&message_id| IndexMessageJob { message_id }), &mut tx).await?;

    auditing::audit(&new_thread, Act::Split, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    let mut effects = Effects::new()
        .thread_visibility_changed(from, thread, &message.tags)
        .thread_visibility_changed(to, &new_thread, &[]);

    if from.forum_id != to.forum_id {
        effects = effects.unread_changed(from.forum_id).unread_changed(to.forum_id);
    }

    Ok((new_thread, effects))
}

async fn lock_thread_messages(thread_id: i64, db: &mut PgConnection) -> Result<(), CoreError> {
    sqlx::query!("SELECT 1 AS locked FROM messages WHERE thread_id = $1 FOR UPDATE", thread_id)
        .fetch_all(db)
        .await?;

    Ok(())
}

pub struct SplitRequest<'a> {
    pub input: &'a NewMessage,
    pub tags: &'a ResolvedTags,
    pub mentions: &'a [(String, i64, bool)],
    pub editor: &'a Editor,
    pub opts: UpdateOptions<'a>,
    pub to: &'a Forum,
    pub user_id: i64,
}

pub async fn split_message(
    target: MessageRef<'_>,
    request: SplitRequest<'_>,
    db: &mut PgConnection,
) -> Result<(Thread, Effects), CoreError> {
    let mut tx = db.begin().await?;

    let updated = update::update_message(
        target,
        request.input,
        request.tags,
        request.mentions,
        request.editor,
        request.opts,
        &mut tx,
    )
    .await?;

    let (new_thread, split) = split_thread(
        target.thread,
        target.message,
        &request.input.subject,
        target.forum,
        request.to,
        request.user_id,
        &mut tx,
    )
    .await?;

    tx.commit().await?;

    Ok((new_thread, updated.merge(split)))
}

fn thread_path(forum: &Forum, thread: &Thread) -> String {
    format!("/{}{}", forum.slug, thread.slug)
}

async fn update_audited(
    forum: &Forum,
    thread: &Thread,
    query: &'static str,
    act: Act,
    user_id: i64,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let mut tx = db.begin().await?;

    lock_open_thread_exclusive(thread.thread_id, &mut tx).await?;

    let updated: Thread = sqlx::query_as(query).bind(thread.thread_id).fetch_one(&mut *tx).await?;

    auditing::audit(&updated, act, Some(user_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new().thread_changed(forum, thread, &[]))
}
