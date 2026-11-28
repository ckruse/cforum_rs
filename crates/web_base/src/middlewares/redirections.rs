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

use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use cf_domains::{AppState, redirections};

use crate::helpers;

pub async fn redirect(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let lookup = matches!(*request.method(), Method::GET | Method::HEAD);
    let path = request.uri().path().to_owned();

    let response = next.run(request).await;

    if !lookup || response.status() != StatusCode::NOT_FOUND {
        return response;
    }

    match redirections::find(&path, &state.pool).await {
        Ok(Some(redirection)) => {
            let status = u16::try_from(redirection.http_status)
                .ok()
                .and_then(|status| StatusCode::from_u16(status).ok())
                .filter(StatusCode::is_redirection)
                .unwrap_or(StatusCode::MOVED_PERMANENTLY);

            helpers::redirect(status, &redirection.destination)
        }

        Ok(None) => response,

        Err(e) => {
            tracing::warn!(error = ?e, path, "could not look up redirection");
            response
        }
    }
}
