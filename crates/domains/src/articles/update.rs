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
use sqlx::{Connection, PgConnection};

use super::{ArticleOptions, NewArticle, thumbnail};
use crate::effects::Effects;
use crate::messages::MessageRef;
use crate::messages::create::optional;
use crate::messages::jobs::NotifyNewThreadJob;
use crate::messages::update::{Editor, UpdateOptions, update_message};
use crate::tags::ResolvedTags;

pub async fn update_article(
    target: MessageRef<'_>,
    input: &NewArticle,
    tags: &ResolvedTags,
    editor: &Editor,
    opts: ArticleOptions<'_, UpdateOptions<'_>>,
    db: &mut PgConnection,
) -> Result<Effects, CoreError> {
    let message_id = target.message.message_id;
    let (forum, thread) = (target.forum, target.thread);
    let mut tx = db.begin().await?;

    super::validate(input, Some(target.message), tags, opts.message.settings, opts.message.create_tags, &mut tx)
        .await?
        .into_result()?;

    let old = sqlx::query!("SELECT draft, thumbnail FROM messages WHERE message_id = $1 FOR UPDATE", message_id)
        .fetch_one(&mut *tx)
        .await?;

    let effects = update_message(target, &input.message, tags, &input.mentions, editor, opts.message, &mut tx).await?;

    let stored = match &input.thumbnail {
        Some(bytes) => Some(thumbnail::prepare(bytes, opts.message.settings)?),
        None => None,
    };

    let thumbnail = match (&stored, input.remove_thumbnail) {
        (Some(stored), _) => Some(stored.file_name.as_str()),
        (None, true) => None,
        (None, false) => old.thumbnail.as_deref(),
    };

    sqlx::query!(
        r#"
        UPDATE messages
        SET excerpt = $2, thumbnail = $3, thumbnail_alt = $4, draft = $5
        WHERE message_id = $1
        "#,
        message_id,
        optional(&input.excerpt),
        thumbnail,
        optional(&input.thumbnail_alt),
        input.draft
    )
    .execute(&mut *tx)
    .await?;

    if old.draft && !input.draft {
        cf_jobs::enqueue(NotifyNewThreadJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    if let Some(stored) = &stored {
        stored.store(opts.thumbnail_dir, message_id).await?;
    }

    if let Err(error) = tx.commit().await {
        if let Some(stored) = &stored {
            thumbnail::remove(opts.thumbnail_dir, message_id, &stored.file_name).await;
        }

        return Err(error.into());
    }

    if let Some(old_file) = old.thumbnail.as_deref()
        && thumbnail != Some(old_file)
    {
        thumbnail::remove(opts.thumbnail_dir, message_id, old_file).await;
    }

    let effects = match (old.draft, input.draft) {
        (true, true) => Effects::new(),
        (true, false) => Effects::new().message_created(forum, thread, message_id, true),
        (false, _) => effects,
    };

    Ok(effects)
}
