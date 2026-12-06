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

use std::path::Path;

use cf_core::CoreError;
use cf_core::validations::{self, FieldErrors};
pub use create::create_article;
use sqlx::PgConnection;
pub use update::update_article;

use crate::messages::create::NewMessage;
use crate::messages::{self, Message};
use crate::settings::Options;
use crate::tags::ResolvedTags;

mod create;
pub(crate) mod thumbnail;
mod update;

#[derive(Debug, Clone, Default)]
pub struct NewArticle {
    pub message: NewMessage,
    pub excerpt: String,
    pub thumbnail_alt: String,
    pub draft: bool,
    pub thumbnail: Option<Vec<u8>>,
    pub remove_thumbnail: bool,
    pub mentions: Vec<(String, i64, bool)>,
}

#[derive(Debug, Clone, Copy)]
pub struct ArticleOptions<'a, O> {
    pub message: O,
    pub thumbnail_dir: &'a Path,
}

pub async fn validate(
    input: &NewArticle,
    original: Option<&Message>,
    tags: &ResolvedTags,
    settings: &Options,
    create_tags: bool,
    db: &mut PgConnection,
) -> Result<FieldErrors, CoreError> {
    let mut errors = match original {
        Some(original) => {
            messages::update::validate(&input.message, original, tags, settings, create_tags, &mut *db).await?
        }

        None => messages::create::validate(&input.message, tags, settings, create_tags, &mut *db).await?,
    };

    let excerpt = Some(input.excerpt.as_str());
    let max = settings.max_message_length.unwrap_or(i64::MAX).max(0) as usize;
    validations::max_length(
        &mut errors,
        "excerpt",
        excerpt,
        max,
        &format!("Der Anrisstext darf höchstens {max} Zeichen lang sein."),
    );

    let alt = Some(input.thumbnail_alt.as_str());
    validations::min_length(
        &mut errors,
        "thumbnail_alt",
        alt,
        2,
        "Der Alternativtext muss mindestens 2 Zeichen lang sein.",
    );
    validations::max_length(
        &mut errors,
        "thumbnail_alt",
        alt,
        250,
        "Der Alternativtext darf höchstens 250 Zeichen lang sein.",
    );

    if let Some(bytes) = &input.thumbnail
        && let Err(message) = thumbnail::check(bytes, settings)
    {
        errors.add("thumbnail", message);
    }

    Ok(errors)
}
