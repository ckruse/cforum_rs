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

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use cf_domains::{AppState, media};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::error::WebError;

const CACHED: HeaderValue = HeaderValue::from_static("public, max-age=2592000");
const UNCACHED: HeaderValue = HeaderValue::from_static("no-store");
const SVG_POLICY: HeaderValue =
    HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'");

pub async fn show(
    State(state): State<AppState>,
    Path(filename): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    request: Request,
) -> Result<Response, WebError> {
    let size = params.get("size").map(String::as_str);

    let Some(served) = media::delivery(&state.config.media_dir, &filename, size, &state.pool).await? else {
        return Err(WebError::NotFound);
    };

    let Ok(response) = ServeFile::new(&served.file).oneshot(request).await;

    if response.status() == StatusCode::NOT_FOUND {
        return Err(WebError::NotFound);
    }

    let mut response = response.map(Body::new).into_response();
    let content_type =
        HeaderValue::from_str(&served.content_type).map_err(|error| WebError::Internal(error.to_string()))?;
    let headers = response.headers_mut();

    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(header::CACHE_CONTROL, if served.lasting { CACHED } else { UNCACHED });

    if served.content_type == "image/svg+xml" {
        headers.insert(header::CONTENT_SECURITY_POLICY, SVG_POLICY);
    }

    Ok(response)
}
