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
use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::Response;
use cf_domains::paths as domain_paths;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::{blog, helpers};

#[debug_handler]
pub async fn index(ctx: Ctx) -> Result<Response, WebError> {
    blog::blog_forum(&ctx)?;

    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &domain_paths::users_url(&ctx.config)))
}

#[debug_handler]
pub async fn show(ctx: Ctx, Path(id): Path<String>) -> Result<Response, WebError> {
    blog::blog_forum(&ctx)?;
    let user_id = id.parse::<i64>().map_err(|_| WebError::NotFound)?;

    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &domain_paths::user_url(&ctx.config, user_id)))
}
