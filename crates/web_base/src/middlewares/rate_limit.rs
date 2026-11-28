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

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::rate_limit::{RateLimiter, ip_key};

use crate::error::WebError;
use crate::middlewares::client_ip::ClientIp;

pub async fn by_ip(
    State(limiter): State<Arc<RateLimiter>>,
    ClientIp(ip): ClientIp,
    request: Request,
    next: Next,
) -> Response {
    match limiter.hit(&ip_key(ip)).await {
        Ok(()) => next.run(request).await,
        Err(retry_after) => {
            tracing::info!(%ip, path = request.uri().path(), "rate limit exceeded");

            WebError::TooManyRequests(retry_after).into_response()
        }
    }
}
