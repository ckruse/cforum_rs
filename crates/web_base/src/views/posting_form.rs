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

use cf_core::validations::FieldErrors;
use cf_domains::media;
use cf_domains::settings::Options;

use crate::helpers::DEFAULT_MAX_TAGS;
use crate::message_input::MessageInput;
use crate::middlewares::context::Ctx;

#[derive(Debug)]
pub struct TagInputs {
    pub inputs: Vec<(usize, String)>,
    pub min: i64,
    max: usize,
    unknown: Vec<String>,
}

impl TagInputs {
    pub fn new(settings: &Options, values: &[String], unknown: Vec<String>) -> Self {
        let max = settings.max_tags_per_message.unwrap_or(DEFAULT_MAX_TAGS).max(0) as usize;
        let inputs = (0..max.max(values.len()))
            .map(|i| (i + 1, values.get(i).cloned().unwrap_or_default()))
            .collect();

        Self {
            inputs,
            min: settings.min_tags_per_message.unwrap_or_default(),
            max,
            unknown,
        }
    }

    pub fn is_unknown(&self, value: &str) -> bool {
        self.unknown.contains(&value.trim().to_lowercase())
    }

    pub fn help(&self) -> String {
        if self.min > 0 {
            format!("Mindestens {}, höchstens {} Tags.", self.min, self.max)
        } else {
            format!("Höchstens {} Tags.", self.max)
        }
    }
}

pub enum Authorship<'a> {
    New(&'a Ctx),
    Existing { editable: bool },
}

#[derive(Debug)]
pub struct PostingFormFields {
    pub form_data: MessageInput,
    pub errors: FieldErrors,
    pub tags: TagInputs,
    pub preview: Option<String>,
    pub preview_author: String,
    pub show_author: bool,
    pub anonymous: bool,
    pub min_length: i64,
    pub max_length: i64,
    pub upload_max: i64,
}

impl PostingFormFields {
    pub fn new(
        settings: &Options,
        authorship: Authorship<'_>,
        form_data: MessageInput,
        errors: FieldErrors,
        unknown_tags: Vec<String>,
        preview: Option<String>,
    ) -> Self {
        let (show_author, anonymous, preview_author) = match authorship {
            Authorship::New(ctx) => match ctx.current_user.as_deref() {
                Some(user) => (false, false, user.username.clone()),
                None => (true, true, form_data.author.clone()),
            },
            Authorship::Existing { editable } => (editable, false, form_data.author.clone()),
        };

        Self {
            tags: TagInputs::new(settings, &form_data.tags, unknown_tags),
            min_length: settings.min_message_length.unwrap_or_default(),
            max_length: settings.max_message_length.unwrap_or_default(),
            upload_max: media::max_upload_bytes(settings),
            preview_author,
            show_author,
            anonymous,
            form_data,
            errors,
            preview,
        }
    }
}
