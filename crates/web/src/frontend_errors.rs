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

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, post};
use cf_domains::AppState;
use cf_web_base::middlewares::url_rewrite::HostForum;
use cf_web_base::middlewares::{csrf, rate_limit};
use serde::Deserialize;
use url::Url;

#[cfg(test)]
mod tests;

const UPSTREAM: &str = "https://appsignal-endpoint.net/collect";
const MAX_BODY_SIZE: usize = 64 * 1024;
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct Forwarder {
    client: reqwest::Client,
    key: String,
}

#[derive(Deserialize)]
struct Params {
    version: Option<String>,
}

pub fn route(state: &AppState, key: &str) -> Result<MethodRouter, reqwest::Error> {
    let forwarder = Forwarder {
        client: reqwest::Client::builder().timeout(UPSTREAM_TIMEOUT).build()?,
        key: key.to_owned(),
    };

    Ok(post(forward)
        .with_state(forwarder)
        .layer(DefaultBodyLimit::max(MAX_BODY_SIZE))
        .layer(from_fn_with_state(state.limits.frontend_errors_ip.clone(), rate_limit::by_ip))
        .layer(from_fn_with_state(state.clone(), same_origin_only)))
}

async fn same_origin_only(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let host_forum = request
        .extensions()
        .get::<HostForum>()
        .map(|HostForum(forum)| forum.as_ref());
    let expected = csrf::expected_origin(&state, host_forum);

    if csrf::same_origin(request.headers(), &expected) {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

async fn forward(
    State(forwarder): State<Forwarder>,
    Query(params): Query<Params>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    let mut request = forwarder
        .client
        .post(upstream_url(&forwarder.key, params.version.as_deref()))
        .body(body);

    if let Some(content_type) = headers.get(header::CONTENT_TYPE) {
        request = request.header(header::CONTENT_TYPE, content_type);
    }

    match request.send().await {
        Ok(response) if response.status().is_success() => {}
        Ok(response) => tracing::warn!(status = %response.status(), "frontend errors: upstream rejected report"),
        Err(error) => tracing::warn!(%error, "frontend errors: forwarding failed"),
    }

    StatusCode::ACCEPTED
}

fn upstream_url(key: &str, version: Option<&str>) -> Url {
    let mut url = Url::parse(UPSTREAM).expect("upstream url is valid");
    url.query_pairs_mut().append_pair("api_key", key);

    if let Some(version) = version {
        url.query_pairs_mut().append_pair("version", version);
    }

    url
}
