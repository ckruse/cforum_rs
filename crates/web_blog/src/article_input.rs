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

use axum::extract::{FromRequest, Request};
use cf_domains::articles::NewArticle;
use cf_domains::messages::Message;
use cf_domains::messages::create::NewMessage;
use cf_web_base::form::{FormRejection, MultipartForm};
use cf_web_base::message_input::{MessageInput, normalize_content};
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ArticleFields {
    pub excerpt: String,
    #[serde(deserialize_with = "detrim::string")]
    pub thumbnail_alt: String,
    pub draft: bool,
    pub remove_thumbnail: bool,
}

impl ArticleFields {
    pub fn for_edit(message: &Message) -> Self {
        Self {
            excerpt: message.excerpt.clone().unwrap_or_default(),
            thumbnail_alt: message.thumbnail_alt.clone().unwrap_or_default(),
            draft: message.draft,
            remove_thumbnail: false,
        }
    }

    pub fn to_new_article(&self, message: NewMessage, thumbnail: Option<Vec<u8>>) -> NewArticle {
        NewArticle {
            message,
            excerpt: normalize_content(&self.excerpt),
            thumbnail_alt: self.thumbnail_alt.clone(),
            draft: self.draft,
            thumbnail,
            remove_thumbnail: self.remove_thumbnail,
            mentions: Vec::new(),
        }
    }
}

pub struct ArticleForm {
    pub message: MessageInput,
    pub article: ArticleFields,
    pub thumbnail: Option<Vec<u8>>,
}

impl<S> FromRequest<S> for ArticleForm
where
    S: Send + Sync,
{
    type Rejection = FormRejection;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let form = MultipartForm::from_request(req, state).await?;

        Ok(Self {
            message: form.data()?,
            article: form.data()?,
            thumbnail: form.file("thumbnail").map(|file| file.bytes.clone()),
        })
    }
}
