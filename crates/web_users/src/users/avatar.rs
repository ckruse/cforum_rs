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
use axum::extract::{Multipart, Path, State};
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::accounts::{self, AvatarError};
use cf_domains::{AppState, media};
use tower_sessions::Session;

use super::editable_user;
use crate::error::WebError;
use crate::helpers::{self, ReadError};
use crate::middlewares::context::Ctx;
use crate::paths;

#[debug_handler]
pub async fn upload(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Path(user_id): Path<i64>,
    mut multipart: Multipart,
) -> Result<Response, WebError> {
    let (user, _own) = editable_user(&state, &ctx, user_id).await?;
    let edit_url = paths::edit_user_url(&ctx, user.user_id);

    let max_mb = media::max_filesize_mb(&ctx.settings);
    let limit = usize::try_from(max_mb * 1024 * 1024).unwrap_or(usize::MAX);

    let flash = match helpers::read_upload(&mut multipart, "avatar", limit).await {
        Ok(Some((bytes, _))) if !bytes.is_empty() => {
            match accounts::replace_avatar(&state.config.avatar_dir, user.user_id, bytes, &state.pool).await {
                Ok(effects) => {
                    effects.apply(&state).await;
                    "Der Avatar wurde gespeichert.".to_owned()
                }
                Err(AvatarError::Failed(error)) => return Err(error.into()),
                Err(error) => error.to_string(),
            }
        }

        Ok(_) => "Bitte wählen Sie ein Bild aus.".to_owned(),
        Err(ReadError::TooLarge) => format!("Das Bild ist zu groß (höchstens {max_mb} MB)."),
        Err(ReadError::Multipart(_)) => "Das Bild konnte nicht übertragen werden.".to_owned(),
    };

    session.insert("flash", flash).await?;

    Ok(Redirect::to(&edit_url).into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Path(user_id): Path<i64>,
) -> Result<Response, WebError> {
    let (user, _own) = editable_user(&state, &ctx, user_id).await?;

    accounts::delete_avatar(&state.config.avatar_dir, user.user_id, &state.pool)
        .await?
        .apply(&state)
        .await;

    session.insert("flash", "Der Avatar wurde gelöscht.").await?;

    Ok(Redirect::to(&paths::edit_user_url(&ctx, user.user_id)).into_response())
}
