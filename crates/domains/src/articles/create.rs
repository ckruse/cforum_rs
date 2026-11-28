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
use sqlx::{Connection, PgConnection};

use super::{ArticleOptions, NewArticle, thumbnail};
use crate::effects::Effects;
use crate::forums::Forum;
use crate::messages::create::{CreateOptions, optional};
use crate::tags::ResolvedTags;
use crate::threads::Thread;
use crate::threads::create::create_thread;

pub async fn create_article(
    forum: &Forum,
    input: &NewArticle,
    tags: &ResolvedTags,
    opts: ArticleOptions<'_, CreateOptions<'_>>,
    db: &mut PgConnection,
) -> Result<(Thread, Effects), CoreError> {
    let mut tx = db.begin().await?;

    super::validate(input, None, tags, opts.message.settings, opts.message.create_tags, &mut tx)
        .await?
        .into_result()?;

    let (thread, effects) = create_thread(forum, &input.message, tags, &input.mentions, opts.message, &mut tx).await?;
    let message_id = thread.message_id;

    let stored = match &input.thumbnail {
        Some(bytes) => Some(thumbnail::prepare(bytes, opts.message.settings)?),
        None => None,
    };

    let file_name = stored.as_ref().map(|stored| stored.file_name.as_str());

    sqlx::query!(
        r#"
        UPDATE messages
        SET format = 'markdown-blog', excerpt = $2, thumbnail = $3, thumbnail_alt = $4, draft = $5
        WHERE message_id = $1
        "#,
        message_id,
        optional(&input.excerpt),
        file_name,
        optional(&input.thumbnail_alt),
        input.draft
    )
    .execute(&mut *tx)
    .await?;

    if let Some(stored) = &stored {
        stored.store(opts.thumbnail_dir, message_id).await?;
    }

    if let Err(error) = tx.commit().await {
        if let Some(file_name) = file_name {
            thumbnail::remove(opts.thumbnail_dir, message_id, file_name).await;
        }

        return Err(error.into());
    }

    let effects = if input.draft { Effects::new() } else { effects };

    Ok((thread, effects))
}
