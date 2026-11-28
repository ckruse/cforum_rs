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

use std::collections::HashMap;

use axum::extract::{FromRequestParts, Path};
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::AppState;
use cf_domains::tags::{self, Tag};
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;

pub struct TagAction {
    pub ctx: Ctx,
    pub state: AppState,
    pub session: Session,
    pub tag: Tag,
}

impl TagAction {
    pub async fn redirect(&self, flash: &str, url: &str) -> Result<Response, WebError> {
        self.session.insert("flash", flash).await?;

        Ok(Redirect::to(url).into_response())
    }
}

impl FromRequestParts<AppState> for TagAction {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        CurrentUser::from_request_parts(parts, state).await?;
        let ctx = Ctx::from_request_parts(parts, state).await?;
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|(_, msg)| WebError::Internal(msg.to_owned()))?;
        let Path(params) = Path::<HashMap<String, String>>::from_request_parts(parts, state)
            .await
            .map_err(|_| WebError::NotFound)?;

        let slug = params.get("name").ok_or(WebError::NotFound)?;
        let tag = tags::get_tag_by_slug(slug, &state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        Ok(Self {
            state: state.clone(),
            ctx,
            session,
            tag,
        })
    }
}
