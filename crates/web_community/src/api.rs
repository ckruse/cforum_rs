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

use axum::extract::{Multipart, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, debug_handler};
use cf_domains::media::{self, UploadError};
use cf_domains::{AppState, accounts, profiles, tags};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ApiError;
use crate::middlewares::context::Ctx;
use crate::views::{advent, mails, message};
use crate::{helpers, paths};

const MAX_SUGGESTIONS: i64 = 10;
const MAX_PREVIEW_BYTES: usize = 64 * 1024;

#[derive(Debug, Default, Deserialize)]
pub struct UsersParams {
    #[serde(default)]
    s: String,
    #[serde(default, rename = "match")]
    matching: profiles::NameMatch,
    #[serde(default, rename = "self")]
    include_self: bool,
}

#[derive(Debug, Serialize)]
pub struct FoundUser {
    user_id: i64,
    username: String,
    avatar: Option<String>,
}

#[debug_handler]
pub async fn users(
    State(state): State<AppState>,
    ctx: Ctx,
    Query(params): Query<UsersParams>,
) -> Result<impl IntoResponse, ApiError> {
    let term = params.s.trim();

    let users = if term.is_empty() {
        Vec::new()
    } else {
        let except = if params.include_self { None } else { ctx.user_id() };
        profiles::suggest_users(term, params.matching, except, MAX_SUGGESTIONS, &state.pool).await?
    };

    let found = users
        .into_iter()
        .map(|user| FoundUser {
            avatar: paths::avatar_url(&ctx.config, Some(&user)),
            user_id: user.user_id,
            username: user.username,
        })
        .collect::<Vec<_>>();

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(found)))
}

#[debug_handler]
pub async fn tags(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let choices = tags::list_suggestions(&state.pool).await?;

    Ok(([(header::CACHE_CONTROL, "private, max-age=300")], Json(choices)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewKind {
    Posting,
    Mail,
    Advent,
}

#[derive(Debug, Deserialize)]
pub struct PreviewRequest {
    content: String,
    kind: PreviewKind,
}

#[derive(Debug, Serialize)]
pub struct PreviewResponse {
    html: String,
}

#[debug_handler]
pub async fn preview(
    State(state): State<AppState>,
    ctx: Ctx,
    Json(request): Json<PreviewRequest>,
) -> Result<Response, ApiError> {
    if request.content.len() > MAX_PREVIEW_BYTES {
        return Ok(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    }

    let html = match request.kind {
        PreviewKind::Posting => {
            let mentions = accounts::resolve_mentions(&request.content, &state.pool).await?;
            message::preview_html(&ctx, &request.content, &mentions)
        }

        PreviewKind::Mail => mails::body_html(&ctx, &request.content, "preview"),
        PreviewKind::Advent => advent::preview_html(&ctx, &request.content),
    };

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(PreviewResponse { html })).into_response())
}

fn image_error(status: StatusCode, message: impl Into<String>) -> Response {
    let body = Json(json!({ "error": message.into() }));
    (status, [(header::CACHE_CONTROL, "private, no-cache")], body).into_response()
}

#[debug_handler]
pub async fn upload_image(
    State(state): State<AppState>,
    ctx: Ctx,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let owner_id = ctx.user_id();

    if owner_id.is_none() && media::guest_limit_reached(&state.pool).await? {
        return Ok(image_error(
            StatusCode::TOO_MANY_REQUESTS,
            "Gerade wurden zu viele Bilder ohne Anmeldung hochgeladen. Bitte versuchen Sie es später noch einmal oder \
             melden Sie sich an.",
        ));
    }

    let max_mb = media::max_filesize_mb(&ctx.settings);
    let limit = usize::try_from(max_mb * 1024 * 1024).unwrap_or(usize::MAX);

    let image = match helpers::read_upload(&mut multipart, "image", limit).await {
        Ok(image) => image,

        Err(helpers::ReadError::Multipart(error)) if error.status() != StatusCode::PAYLOAD_TOO_LARGE => {
            return Ok(image_error(
                error.status(),
                "Das Bild konnte nicht übertragen werden. Bitte versuchen Sie es noch einmal.",
            ));
        }

        Err(_) => {
            return Ok(image_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("Das Bild ist zu groß (höchstens {max_mb} MB)."),
            ));
        }
    };

    let Some((bytes, orig_name)) = image.filter(|(bytes, _)| !bytes.is_empty()) else {
        return Ok(image_error(StatusCode::UNPROCESSABLE_ENTITY, "Bitte wählen Sie ein Bild aus."));
    };

    let filename =
        match media::upload(&state.config.media_dir, &bytes, orig_name.as_deref(), owner_id, &state.pool).await {
            Ok(filename) => filename,

            Err(UploadError::Invalid(error)) => {
                return Ok(image_error(StatusCode::UNPROCESSABLE_ENTITY, error.to_string()));
            }

            Err(UploadError::Failed(error)) => return Err(error.into()),
        };

    let location = cf_domains::paths::image_url(&ctx.config, &filename);

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(json!({ "location": location }))).into_response())
}
