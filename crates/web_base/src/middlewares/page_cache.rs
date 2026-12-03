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

use std::io::{Read, Write};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::AppState;
use cf_domains::page_cache::{CacheKey, CachePolicy, CachedPage, PageMeta, Site, Slot};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use jiff::Timestamp;
use jiff::fmt::rfc2822::{DateTimeParser, DateTimePrinter};

use crate::SESSION_COOKIE;
use crate::middlewares::context::{ANONYMOUS_COOKIE, Anonymous};
use crate::middlewares::remember_me;
use crate::middlewares::url_rewrite::host_forum;
use crate::page_cache::PageKind;
use crate::view_options::{ViewOptions, cookie};

const FOLLOWER_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_CONTENT_TYPE: &str = "text/html; charset=utf-8";
const VARY: HeaderValue = HeaderValue::from_static("accept-encoding, cookie");
const NO_CACHE: HeaderValue = HeaderValue::from_static("no-cache");

#[cfg(test)]
mod tests;

struct Lookup {
    key: CacheKey,
    kind: PageKind,
    options: ViewOptions,
}

pub async fn serve(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let Some(lookup) = cache_key(&state, &request) else {
        return next.run(request).await;
    };

    let gzip = accepts_gzip(request.headers());
    let conditional = Conditional::new(request.headers());

    if let Some(response) = cached_response(&state, &lookup.key, gzip, &conditional).await {
        return response;
    }

    match state.page_cache.acquire(&lookup.key) {
        Slot::Follower(mut leader) => {
            let _ = tokio::time::timeout(FOLLOWER_TIMEOUT, leader.changed()).await;

            match cached_response(&state, &lookup.key, gzip, &conditional).await {
                Some(response) => response,
                None => next.run(request).await,
            }
        }

        Slot::Leader(guard) => {
            let is_get = request.method() == Method::GET;
            let generation = state.page_cache.generation();

            let response = next.run(request).await;
            let response = store(&state, &lookup, is_get, generation, &conditional, response).await;

            drop(guard);
            response
        }
    }
}

fn cache_key(state: &AppState, request: &Request) -> Option<Lookup> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return None;
    }

    let headers = request.headers();

    if cookie(headers, SESSION_COOKIE).is_some()
        || cookie(headers, remember_me::COOKIE_NAME).is_some()
        || cookie(headers, ANONYMOUS_COOKIE).is_some()
    {
        return None;
    }

    let options = request.extensions().get::<ViewOptions>()?;

    if !options.cacheable() {
        return None;
    }

    let forums = state.forums();
    let path = request.uri().path();

    let (site, kind) = match host_forum(&forums, request) {
        Some(forum) => (Site::Blog(forum.forum_id), PageKind::classify_blog(path)),
        None => (Site::Forum, PageKind::classify(path, &forums)),
    };

    if kind == PageKind::Other {
        return None;
    }

    let key = CacheKey::new(site, path, &options.variant(kind.dims()))?;

    Some(Lookup {
        key,
        kind,
        options: options.clone(),
    })
}

#[derive(Debug, Default)]
struct Conditional {
    if_none_match: Vec<String>,
    if_modified_since: Option<Timestamp>,
}

impl Conditional {
    fn new(headers: &HeaderMap) -> Self {
        let if_none_match = headers
            .get_all(header::IF_NONE_MATCH)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect();

        let if_modified_since = headers
            .get(header::IF_MODIFIED_SINCE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| DateTimeParser::new().parse_timestamp(value).ok());

        Self {
            if_none_match,
            if_modified_since,
        }
    }

    fn matches(&self, meta: &PageMeta) -> bool {
        if !self.if_none_match.is_empty() {
            let etag = opaque_tag(&meta.etag);

            return self
                .if_none_match
                .iter()
                .any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == etag);
        }

        self.if_modified_since
            .is_some_and(|since| meta.stored_at <= since.as_second())
    }
}

fn opaque_tag(etag: &[u8]) -> String {
    let hex = etag.iter().map(|b| format!("{b:02x}")).collect::<String>();
    format!("\"{hex}\"")
}

fn last_modified(stored_at: i64) -> Option<HeaderValue> {
    let timestamp = Timestamp::from_second(stored_at).ok()?;
    let value = DateTimePrinter::new().timestamp_to_rfc9110_string(&timestamp).ok()?;

    HeaderValue::from_str(&value).ok()
}

fn cache_control(max_age: Option<u32>) -> HeaderValue {
    match max_age {
        Some(max_age) => HeaderValue::from_str(&format!("max-age={max_age}")).unwrap_or(NO_CACHE),
        None => NO_CACHE,
    }
}

fn validators(headers: &mut HeaderMap, meta: &PageMeta) {
    headers.insert(header::VARY, VARY);

    if let Ok(etag) = HeaderValue::from_str(&format!("W/{}", opaque_tag(&meta.etag))) {
        headers.insert(header::ETAG, etag);
    }

    if let Some(last_modified) = last_modified(meta.stored_at) {
        headers.insert(header::LAST_MODIFIED, last_modified);
    }

    headers.insert(header::CACHE_CONTROL, cache_control(meta.max_age));
}

fn not_modified(response: Response) -> Response {
    let (mut parts, _) = response.into_parts();

    parts.status = StatusCode::NOT_MODIFIED;
    parts.headers.remove(header::CONTENT_TYPE);
    parts.headers.remove(header::CONTENT_LENGTH);

    Response::from_parts(parts, Body::empty())
}

async fn cached_response(state: &AppState, key: &CacheKey, gzip: bool, conditional: &Conditional) -> Option<Response> {
    let page = state.page_cache.get(key).await?;
    respond(page, gzip, conditional)
}

fn respond(page: CachedPage, gzip: bool, conditional: &Conditional) -> Option<Response> {
    let meta = page.meta;

    let mut response = if conditional.matches(&meta) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        content_response(&page.content_type, page.body, gzip)?
    };

    let headers = response.headers_mut();
    headers.insert(header::HeaderName::from_static("x-cache"), header::HeaderValue::from_static("hit"));
    validators(headers, &meta);

    response.extensions_mut().insert(Anonymous);

    Some(response)
}

fn content_response(content_type: &str, body: Vec<u8>, gzip: bool) -> Option<Response> {
    let content_type = HeaderValue::from_str(content_type).ok()?;

    let mut response = if gzip {
        let mut response = Body::from(body).into_response();

        response
            .headers_mut()
            .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));

        response
    } else {
        let mut decompressed = Vec::new();
        GzDecoder::new(body.as_slice()).read_to_end(&mut decompressed).ok()?;
        Body::from(decompressed).into_response()
    };

    response.headers_mut().insert(header::CONTENT_TYPE, content_type);

    Some(response)
}

async fn store(
    state: &AppState,
    lookup: &Lookup,
    is_get: bool,
    generation: u64,
    conditional: &Conditional,
    response: Response,
) -> Response {
    let Lookup { key, kind, options } = lookup;
    let (mut parts, body) = response.into_parts();

    let Some(policy) = parts.extensions.remove::<CachePolicy>() else {
        return Response::from_parts(parts, body);
    };

    let storable = is_get
        && parts.status == StatusCode::OK
        && !parts.headers.contains_key(header::SET_COOKIE)
        && !parts.headers.contains_key(header::CONTENT_ENCODING);

    if !storable {
        return Response::from_parts(parts, body);
    }

    let read = options.read_dims();

    if !read.is_subset(kind.dims()) {
        tracing::error!(?key, ?kind, ?read, "handler read view options not covered by page kind, not caching");
        return Response::from_parts(parts, body);
    }

    let bytes = match axum::body::to_bytes(body, usize::MAX).await {
        Ok(bytes) => bytes,

        Err(e) => {
            tracing::error!(error = ?e, ?key, "could not read response body for page cache");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };

    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or(DEFAULT_CONTENT_TYPE);

    let meta = match compress(&bytes) {
        Ok(compressed) => Some(
            state
                .page_cache
                .store(key, content_type, compressed, policy, generation)
                .await,
        ),

        Err(e) => {
            tracing::warn!(error = ?e, ?key, "could not compress page for page cache");
            None
        }
    };

    let mut response = Response::from_parts(parts, Body::from(bytes));

    let Some(meta) = meta else {
        return response;
    };

    validators(response.headers_mut(), &meta);

    if conditional.matches(&meta) {
        return not_modified(response);
    }

    response
}

fn compress(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    encoder.finish()
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    let mut gzip = None;
    let mut wildcard = None;

    let items = headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','));

    for item in items {
        let mut parts = item.split(';').map(str::trim);
        let coding = parts.next().unwrap_or_default();

        let quality = parts
            .find_map(|param| param.strip_prefix("q="))
            .map_or(1.0, |q| q.parse::<f32>().unwrap_or(0.0));

        if coding.eq_ignore_ascii_case("gzip") {
            gzip = Some(quality);
        } else if coding == "*" {
            wildcard = Some(quality);
        }
    }

    gzip.or(wildcard).is_some_and(|quality| quality > 0.0)
}
