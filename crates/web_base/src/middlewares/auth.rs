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

use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use cf_domains::accounts::SessionUser;
use cf_domains::forums::Forum;

use crate::error::WebError;
use crate::middlewares::context::Ctx;

pub struct CurrentUser(pub Arc<SessionUser>);

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;

        match ctx.current_user.clone() {
            Some(user) => Ok(Self(user)),
            None => Err(WebError::Forbidden),
        }
    }
}

pub struct Admin(pub Arc<SessionUser>);

impl<S: Send + Sync> FromRequestParts<S> for Admin {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;

        match ctx.current_user.clone() {
            Some(user) if user.admin => Ok(Self(user)),
            _ => Err(WebError::Forbidden),
        }
    }
}

pub struct Moderator {
    pub user: Arc<SessionUser>,
    pub forums: Vec<Arc<Forum>>,
}

impl<S: Send + Sync> FromRequestParts<S> for Moderator {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;

        match ctx.current_user.clone() {
            Some(user) if !ctx.moderated_forums.is_empty() => Ok(Self {
                user,
                forums: ctx.moderated_forums.clone(),
            }),
            _ => Err(WebError::Forbidden),
        }
    }
}
