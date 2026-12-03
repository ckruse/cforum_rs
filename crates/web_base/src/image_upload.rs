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
use axum::http::StatusCode;
use cf_core::CoreError;
use cf_domains::AppState;
use cf_domains::media::{self, UploadError};

use crate::middlewares::context::Ctx;

#[derive(Debug)]
pub enum ImageError {
    GuestLimit,
    TooLarge { max_mb: i64 },
    Empty,
    Invalid(String),
    Failed(CoreError),
}

impl ImageError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::GuestLimit => StatusCode::TOO_MANY_REQUESTS,
            Self::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Empty | Self::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Failed(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::GuestLimit => "Gerade wurden zu viele Bilder ohne Anmeldung hochgeladen. Bitte versuchen Sie es \
                                 später noch einmal oder melden Sie sich an."
                .to_owned(),
            Self::TooLarge { max_mb } => format!("Das Bild ist zu groß (höchstens {max_mb} MB)."),
            Self::Empty => "Bitte wählen Sie ein Bild aus.".to_owned(),
            Self::Invalid(error) => error.clone(),
            Self::Failed(_) => "Das Bild konnte nicht gespeichert werden.".to_owned(),
        }
    }
}

pub fn max_filesize_mb(ctx: &Ctx) -> i64 {
    media::max_filesize_mb(&ctx.settings)
}

pub fn byte_limit(ctx: &Ctx) -> usize {
    usize::try_from(max_filesize_mb(ctx) * 1024 * 1024).unwrap_or(usize::MAX)
}

pub async fn store(state: &AppState, ctx: &Ctx, bytes: &[u8], orig_name: Option<&str>) -> Result<String, ImageError> {
    let owner_id = ctx.user_id();

    if owner_id.is_none()
        && media::guest_limit_reached(&state.pool)
            .await
            .map_err(ImageError::Failed)?
    {
        return Err(ImageError::GuestLimit);
    }

    if bytes.is_empty() {
        return Err(ImageError::Empty);
    }

    let filename = match media::upload(&state.config.media_dir, bytes, orig_name, owner_id, &state.pool).await {
        Ok(filename) => filename,
        Err(UploadError::Invalid(error)) => return Err(ImageError::Invalid(error.to_string())),
        Err(UploadError::Failed(error)) => return Err(ImageError::Failed(error)),
    };

    Ok(cf_domains::paths::image_url(&ctx.config, &filename))
}
