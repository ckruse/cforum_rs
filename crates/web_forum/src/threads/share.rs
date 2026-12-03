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
use axum::debug_handler;
use axum::extract::multipart::Field;
use axum::extract::{Multipart, State};
use axum::response::{IntoResponse, Response};
use cf_core::validations::FieldErrors;
use cf_domains::AppState;
use cf_domains::messages::composition;
use tower_cookies::Cookies;

use super::utils::{check_create_access, new_thread_form};
use crate::error::WebError;
use crate::image_upload::{self, ImageError};
use crate::message_input::MessageInput;
use crate::middlewares::context::Ctx;
use crate::{paths, spam};

const MAX_TEXT_BYTES: usize = 16 * 1024;
const MAX_SUBJECT_CHARS: usize = 250;

#[derive(Debug, Default)]
struct Shared {
    title: String,
    text: String,
    url: String,
    image: Option<(Vec<u8>, Option<String>)>,
    errors: Vec<ImageError>,
    broken: bool,
}

enum Read {
    Done(Vec<u8>),
    TooLarge,
}

async fn read_field(field: &mut Field<'_>, limit: usize) -> Result<Read, axum::extract::multipart::MultipartError> {
    let mut bytes = Vec::new();

    while let Some(chunk) = field.chunk().await? {
        if bytes.len() + chunk.len() > limit {
            return Ok(Read::TooLarge);
        }

        bytes.extend_from_slice(&chunk);
    }

    Ok(Read::Done(bytes))
}

async fn read_shared(ctx: &Ctx, multipart: &mut Multipart) -> Shared {
    let mut shared = Shared::default();

    loop {
        let mut field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => {
                shared.broken = true;
                break;
            }
        };

        let name = field.name().unwrap_or_default().to_owned();
        let image = name == "image";
        let limit = if image {
            image_upload::byte_limit(ctx)
        } else {
            MAX_TEXT_BYTES
        };
        let orig_name = field.file_name().map(str::to_owned);

        let bytes = match read_field(&mut field, limit).await {
            Ok(Read::Done(bytes)) => bytes,

            Ok(Read::TooLarge) if image => {
                shared.errors.push(ImageError::TooLarge {
                    max_mb: image_upload::max_filesize_mb(ctx),
                });
                continue;
            }

            Ok(Read::TooLarge) => continue,

            Err(_) => {
                shared.broken = true;
                break;
            }
        };

        match name.as_str() {
            "image" if shared.image.is_none() && !bytes.is_empty() => shared.image = Some((bytes, orig_name)),
            "title" => shared.title = String::from_utf8_lossy(&bytes).trim().to_owned(),
            "text" => shared.text = String::from_utf8_lossy(&bytes).trim().to_owned(),
            "url" => shared.url = String::from_utf8_lossy(&bytes).trim().to_owned(),
            _ => {}
        }
    }

    shared
}

pub fn shared_content(text: &str, url: &str, image: Option<&str>) -> String {
    let mut parts = Vec::new();

    if !text.is_empty() {
        parts.push(text.to_owned());
    }

    if !url.is_empty() && !text.contains(url) {
        parts.push(format!("<{url}>"));
    }

    if let Some(image) = image {
        parts.push(format!("![]({image})"));
    }

    parts.join("\n\n")
}

#[debug_handler]
pub async fn share(
    State(state): State<AppState>,
    ctx: Ctx,
    cookies: Cookies,
    mut multipart: Multipart,
) -> Result<Response, WebError> {
    check_create_access(&ctx)?;

    spam::NEW_THREAD.start_at(&cookies, &ctx.config, &paths::new_thread_url(&ctx));

    let mut shared = read_shared(&ctx, &mut multipart).await;

    let image = match shared.image.take() {
        Some((bytes, orig_name)) => match image_upload::store(&state, &ctx, &bytes, orig_name.as_deref()).await {
            Ok(location) => Some(location),
            Err(ImageError::Failed(error)) => return Err(error.into()),
            Err(error) => {
                shared.errors.push(error);
                None
            }
        },

        None => None,
    };

    let mut errors = FieldErrors::new();

    for error in &shared.errors {
        errors.add("content", error.message());
    }

    if shared.broken {
        errors.add("content", "Die geteilten Inhalte konnten nicht vollständig übertragen werden.");
    }

    let mut form_data = MessageInput::from_env(&ctx, &cookies);
    form_data.subject = shared.title.chars().take(MAX_SUBJECT_CHARS).collect();
    form_data.content =
        composition::compose(&ctx.settings, None, &shared_content(&shared.text, &shared.url, image.as_deref()));

    Ok(new_thread_form(ctx.clone(), &ctx.settings, form_data, errors, Vec::new(), None).into_response())
}

#[cfg(test)]
mod tests {
    use super::shared_content;

    #[test]
    fn builds_content_from_shared_parts() {
        assert_eq!("", shared_content("", "", None));
        assert_eq!("Schau mal\n\n<https://example.org/>", shared_content("Schau mal", "https://example.org/", None));
        assert_eq!(
            "Schau mal https://example.org/",
            shared_content("Schau mal https://example.org/", "https://example.org/", None)
        );
        assert_eq!("![](/images/a.png)", shared_content("", "", Some("/images/a.png")));
    }
}
