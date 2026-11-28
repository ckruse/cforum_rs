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
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::AppState;
use cf_domains::forums::Forum;

use crate::error::WebError;
use crate::middlewares::url_rewrite::HostForum;

#[cfg(test)]
mod tests;

pub fn expected_origin(state: &AppState, host_forum: Option<&Forum>) -> Option<String> {
    match host_forum.and_then(|forum| forum.host.as_deref()) {
        Some(host) => Some(state.config.origin_for_host(host)),
        None => state.config.origin().map(str::to_owned),
    }
}

pub fn same_origin(headers: &HeaderMap, expected: Option<&str>) -> bool {
    if let Some(site) = headers.get("sec-fetch-site") {
        return matches!(site.as_bytes(), b"same-origin" | b"none");
    }

    match headers.get(header::ORIGIN) {
        Some(origin) => expected.is_some_and(|expected| origin.as_bytes().eq_ignore_ascii_case(expected.as_bytes())),
        None => true,
    }
}

pub async fn protect(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        || same_origin(
            request.headers(),
            expected_origin(
                &state,
                request
                    .extensions()
                    .get::<HostForum>()
                    .map(|HostForum(forum)| forum.as_ref()),
            )
            .as_deref(),
        )
    {
        return next.run(request).await;
    }

    let headers = request.headers();

    tracing::info!(
        path = request.uri().path(),
        sec_fetch_site = ?headers.get("sec-fetch-site"),
        origin = ?headers.get(header::ORIGIN),
        "cross-origin request rejected"
    );

    WebError::Forbidden.into_response()
}
