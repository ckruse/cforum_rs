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
use jiff::tz::TimeZone;
use jiff_sqlx::ToSqlx;
use sqlx::types::Json;
use sqlx::{Connection, PgConnection};

use super::{Flags, Thread, slug};
use crate::auditing::{self, Act};
use crate::badges::NewMessageBadgeDistributorJob;
use crate::effects::Effects;
use crate::forums::Forum;
use crate::messages;
use crate::messages::create::{self, CreateOptions, NewMessage};
use crate::messages::jobs::{IndexMessageImagesJob, NotifyNewThreadJob};
use crate::search::IndexMessageJob;
use crate::settings::Autosubscribe;
use crate::tags::ResolvedTags;

const MAX_SLUG_ATTEMPTS: u32 = 10;

#[tracing::instrument(name = "threads.create_thread", skip_all)]
pub async fn create_thread(
    forum: &Forum,
    input: &NewMessage,
    tags: &ResolvedTags,
    mentions: &[(String, i64, bool)],
    opts: CreateOptions<'_>,
    db: &mut PgConnection,
) -> Result<(Thread, Effects), CoreError> {
    let mut tx = db.begin().await?;

    create::validate(input, tags, opts.settings, opts.create_tags, &mut tx)
        .await?
        .into_result()?;

    let now = Timestamp::now();

    let message_id = create::next_message_id(&mut tx).await?;

    let thread = insert_thread(forum.forum_id, message_id, &input.subject, now, &mut tx).await?;
    let placement = create::Placement {
        thread_id: thread.thread_id,
        forum_id: thread.forum_id,
        parent_id: None,
    };
    let message = create::insert_message(placement, message_id, input, mentions, now, &mut tx).await?;
    create::insert_tags(message_id, tags, opts.create_tags, input.user_id, &mut tx).await?;

    if opts.autosubscribe != Autosubscribe::No
        && let Some(user_id) = input.user_id
    {
        messages::subscribe(user_id, message_id, &mut *tx).await?;
    }

    auditing::audit(&message, Act::Create, input.user_id, &mut tx).await?;

    cf_jobs::enqueue(NotifyNewThreadJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;

    if input.user_id.is_some() {
        cf_jobs::enqueue(NewMessageBadgeDistributorJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    let effects = Effects::new().message_created(forum, &thread, message_id, true);

    Ok((thread, effects))
}

pub(super) async fn insert_thread(
    forum_id: i64,
    message_id: i64,
    subject: &str,
    now: Timestamp,
    db: &mut PgConnection,
) -> Result<Thread, CoreError> {
    let created_at = now.to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    for attempt in 0..MAX_SLUG_ATTEMPTS {
        let thread: Option<Thread> = sqlx::query_as(
            r#"
            INSERT INTO threads (slug, forum_id, message_id, flags, created_at, updated_at, latest_message)
            VALUES ($1, $2, $3, $4, $5, $5, $5)
            ON CONFLICT (slug) DO NOTHING
            RETURNING *
            "#,
        )
        .bind(slug::thread_slug(now, subject, attempt))
        .bind(forum_id)
        .bind(message_id)
        .bind(Json(Flags::default()))
        .bind(created_at)
        .fetch_optional(&mut *db)
        .await?;

        if let Some(thread) = thread {
            return Ok(thread);
        }
    }

    Err(CoreError::General("could not generate a unique thread slug".to_owned()))
}
