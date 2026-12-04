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

use cf_core::{CoreError, time};
use cf_jobs::{CronJob, Job, WorkerJob};
use jiff::{SignedDuration, civil};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::AppState;
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::forums::{self, Forum};
use crate::notifications;
use crate::search::IndexMessageJob;
use crate::settings::ArchiveBy;
use crate::tags::Tag;
use crate::threads::Thread;

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize, Default)]
pub struct ArchiverJob;

impl Job for ArchiverJob {
    const NAME: &'static str = "ArchiverJob";
    const QUEUE: &'static str = "default";
}

impl CronJob for ArchiverJob {
    const SCHEDULE: &'static str = "0 2 * * *";
}

#[derive(Debug, thiserror::Error)]
enum JobError {
    #[error("{0}")]
    Core(#[from] CoreError),
    #[error("{0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("{0}")]
    Jobs(#[from] cf_jobs::JobError),
}

impl From<JobError> for cf_jobs::WorkerError {
    fn from(value: JobError) -> Self {
        cf_jobs::WorkerError::Retry(value.to_string())
    }
}

impl WorkerJob<AppState> for ArchiverJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        let forums = forums::list_forums(&state.pool).await.map_err(JobError::from)?;

        for forum in forums {
            if let Err(error) = archive_forum(&state, &forum).await {
                tracing::error!(%error, forum_id = forum.forum_id, "could not archive forum");
            }
        }

        Ok(())
    }
}

async fn archive_forum(state: &AppState, forum: &Forum) -> Result<(), JobError> {
    let mut effects = Effects::new();
    let result = archive_forum_threads(state, forum, &mut effects).await;
    effects.apply(state).await;
    result
}

async fn archive_forum_threads(state: &AppState, forum: &Forum, effects: &mut Effects) -> Result<(), JobError> {
    let settings = state.settings(Some(forum.forum_id));

    if settings.archiver_active != Some(true) {
        return Ok(());
    }

    if let Some(days) = settings.max_age_deleted
        && days > 0
    {
        let threads = deleted_threads(forum.forum_id, days, &state.pool).await?;
        archive_threads(state, forum, Criterion::Deleted { days }, &threads, effects).await;
    }

    if let Some(days) = settings.max_age_no_archive
        && days > 0
    {
        let threads = no_archive_threads(forum.forum_id, days, &state.pool).await?;
        archive_threads(state, forum, Criterion::NoArchive { days }, &threads, effects).await;
    }

    if let Some(max_messages) = settings.max_messages_per_thread
        && max_messages > 0
    {
        let threads = threads_exceeding_messages(forum.forum_id, max_messages, &state.pool).await?;
        archive_threads(state, forum, Criterion::TooManyMessages, &threads, effects).await;
    }

    if let Some(max_threads) = settings.max_threads
        && max_threads > 0
    {
        let archive_by = settings.archive_by.unwrap_or(ArchiveBy::OldestMessage);
        let threads = threads_exceeding_forum_limit(forum.forum_id, max_threads, archive_by, &state.pool).await?;
        archive_threads(state, forum, Criterion::ForumLimit, &threads, effects).await;
    }

    Ok(())
}

async fn deleted_threads(forum_id: i64, days: i64, db: &PgPool) -> Result<Vec<i64>, JobError> {
    let threads = sqlx::query_scalar!(
        r#"
        SELECT thread_id
        FROM threads
        WHERE
            forum_id = $1
            AND NOT archived
            AND NOT sticky
            AND deleted
            AND latest_message < NOW() AT TIME ZONE 'utc' - make_interval(days => $2::int)
        "#,
        forum_id,
        days as i32
    )
    .fetch_all(db)
    .await?;

    Ok(threads)
}

async fn no_archive_threads(forum_id: i64, days: i64, db: &PgPool) -> Result<Vec<i64>, JobError> {
    let threads = sqlx::query_scalar!(
        r#"
        SELECT thread_id
        FROM threads
        WHERE
            forum_id = $1
            AND NOT archived
            AND NOT sticky
            AND flags->>'no-archive' = 'yes'
            AND latest_message < NOW() AT TIME ZONE 'utc' - make_interval(days => $2::int)
        "#,
        forum_id,
        days as i32
    )
    .fetch_all(db)
    .await?;

    Ok(threads)
}

async fn threads_exceeding_messages(forum_id: i64, max_messages: i64, db: &PgPool) -> Result<Vec<i64>, JobError> {
    let threads = sqlx::query_scalar!(
        r#"
        SELECT thread_id
        FROM threads
        WHERE
            forum_id = $1
            AND NOT archived
            AND NOT sticky
            AND thread_id IN (
                SELECT thread_id
                FROM messages
                WHERE forum_id = $1
                GROUP BY thread_id
                HAVING COUNT(*) > $2
            )
        "#,
        forum_id,
        max_messages
    )
    .fetch_all(db)
    .await?;

    Ok(threads)
}

async fn threads_exceeding_forum_limit(
    forum_id: i64,
    max_threads: i64,
    archive_by: ArchiveBy,
    db: &PgPool,
) -> Result<Vec<i64>, JobError> {
    let count = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM threads WHERE forum_id = $1 AND NOT archived"#,
        forum_id
    )
    .fetch_one(db)
    .await?;

    let limit = count - max_threads;

    if limit <= 0 {
        return Ok(Vec::new());
    }

    let threads = match archive_by {
        ArchiveBy::OldestThread => {
            sqlx::query_scalar!(
                r#"
                SELECT thread_id
                FROM threads
                WHERE forum_id = $1 AND NOT archived AND NOT sticky
                ORDER BY thread_id
                LIMIT $2
                "#,
                forum_id,
                limit
            )
            .fetch_all(db)
            .await?
        }
        ArchiveBy::OldestMessage => {
            sqlx::query_scalar!(
                r#"
                SELECT thread_id
                FROM threads
                WHERE forum_id = $1 AND NOT archived AND NOT sticky
                ORDER BY latest_message, thread_id
                LIMIT $2
                "#,
                forum_id,
                limit
            )
            .fetch_all(db)
            .await?
        }
    };

    Ok(threads)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Criterion {
    Deleted { days: i64 },
    NoArchive { days: i64 },
    TooManyMessages,
    ForumLimit,
}

#[derive(Debug, Clone, Copy)]
struct Locked {
    archived: bool,
    sticky: bool,
    deleted: bool,
    no_archive: bool,
    latest_message: civil::DateTime,
}

impl Locked {
    fn new(thread: &Thread) -> Self {
        Self {
            archived: thread.archived,
            sticky: thread.sticky,
            deleted: thread.deleted,
            no_archive: thread.flags.no_archive,
            latest_message: thread.latest_message.to_jiff(),
        }
    }
}

fn still_applies(criterion: Criterion, thread: Locked, now: civil::DateTime) -> bool {
    if thread.archived || thread.sticky {
        return false;
    }

    let older_than = |days: i64| {
        now.checked_sub(SignedDuration::from_hours(days.saturating_mul(24)))
            .is_ok_and(|cutoff| thread.latest_message < cutoff)
    };

    match criterion {
        Criterion::Deleted { days } => thread.deleted && older_than(days),
        Criterion::NoArchive { days } => thread.no_archive && older_than(days),
        Criterion::TooManyMessages | Criterion::ForumLimit => true,
    }
}

async fn archive_threads(
    state: &AppState,
    forum: &Forum,
    criterion: Criterion,
    thread_ids: &[i64],
    effects: &mut Effects,
) {
    for &thread_id in thread_ids {
        match archive_thread(forum, criterion, thread_id, &state.pool).await {
            Ok(Some(archived)) => *effects = std::mem::take(effects).merge(archived),
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, thread_id, forum_id = forum.forum_id, "could not archive thread");
            }
        }
    }
}

async fn archive_thread(
    forum: &Forum,
    criterion: Criterion,
    thread_id: i64,
    db: &PgPool,
) -> Result<Option<Effects>, JobError> {
    let mut tx = db.begin().await?;

    let thread: Option<Thread> = sqlx::query_as("SELECT * FROM threads WHERE thread_id = $1 FOR UPDATE")
        .bind(thread_id)
        .fetch_optional(&mut *tx)
        .await?;

    let now = time::now_utc();

    let Some(thread) = thread.filter(|thread| still_applies(criterion, Locked::new(thread), now)) else {
        return Ok(None);
    };

    let result = if thread.flags.no_archive {
        let tags: Vec<Tag> = sqlx::query_as(
            r#"
            SELECT DISTINCT t.*
            FROM tags t
            JOIN messages_tags mt ON mt.tag_id = t.tag_id
            JOIN messages m ON m.message_id = mt.message_id
            WHERE m.thread_id = $1
            "#,
        )
        .bind(thread_id)
        .fetch_all(&mut *tx)
        .await?;

        auditing::audit(&thread, Act::Autodestroy, None, &mut tx).await?;

        let message_ids = sqlx::query_scalar!("SELECT message_id FROM messages WHERE thread_id = $1", thread_id)
            .fetch_all(&mut *tx)
            .await?;

        let notified = notifications::delete_message_notifications(&message_ids, &mut *tx).await?;

        cf_jobs::enqueue_many(message_ids.into_iter().map(|message_id| IndexMessageJob { message_id }), &mut tx)
            .await?;

        sqlx::query!("DELETE FROM threads WHERE thread_id = $1", thread_id)
            .execute(&mut *tx)
            .await?;

        (thread, tags, notified)
    } else {
        let thread: Thread = sqlx::query_as("UPDATE threads SET archived = true WHERE thread_id = $1 RETURNING *")
            .bind(thread_id)
            .fetch_one(&mut *tx)
            .await?;

        sqlx::query!("UPDATE messages SET ip = NULL WHERE thread_id = $1", thread_id)
            .execute(&mut *tx)
            .await?;

        sqlx::query!(
            "DELETE FROM subscriptions WHERE message_id IN (SELECT message_id FROM messages WHERE thread_id = $1)",
            thread_id
        )
        .execute(&mut *tx)
        .await?;

        sqlx::query!(
            "DELETE FROM read_messages WHERE message_id IN (SELECT message_id FROM messages WHERE thread_id = $1)",
            thread_id
        )
        .execute(&mut *tx)
        .await?;

        sqlx::query!("DELETE FROM opened_closed_threads WHERE thread_id = $1", thread_id)
            .execute(&mut *tx)
            .await?;

        sqlx::query!("DELETE FROM invisible_threads WHERE thread_id = $1", thread_id)
            .execute(&mut *tx)
            .await?;

        auditing::audit(&thread, Act::Archive, None, &mut tx).await?;

        (thread, Vec::new(), Vec::new())
    };

    tx.commit().await?;

    let (thread, removed_tags, notified) = result;

    Ok(Some(
        Effects::new()
            .thread_visibility_changed(forum, &thread, &removed_tags)
            .unread_changed(forum.forum_id)
            .counts_changed_for(notified),
    ))
}
