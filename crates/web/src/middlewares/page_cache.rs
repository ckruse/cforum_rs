use std::io::{Read, Write};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cf_domains::AppState;
use cf_domains::page_cache::{CacheKey, CachedPage, Site, Slot};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use crate::SESSION_COOKIE;
use crate::middlewares::context::{ANONYMOUS_COOKIE, Anonymous};
use crate::middlewares::remember_me;
use crate::middlewares::url_rewrite::is_blog_host;
use crate::page_cache::{Cacheable, PageKind};
use crate::view_options::{ViewOptions, cookie};

const FOLLOWER_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_CONTENT_TYPE: &str = "text/html; charset=utf-8";
const VARY: HeaderValue = HeaderValue::from_static("accept-encoding, cookie");

pub async fn serve(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let Some((key, kind, options)) = cache_key(&state, &request) else {
        return next.run(request).await;
    };

    let gzip = accepts_gzip(request.headers());

    if let Some(response) = cached_response(&state, &key, gzip).await {
        return response;
    }

    match state.page_cache.acquire(&key) {
        Slot::Follower(mut leader) => {
            let _ = tokio::time::timeout(FOLLOWER_TIMEOUT, leader.changed()).await;

            match cached_response(&state, &key, gzip).await {
                Some(response) => response,
                None => next.run(request).await,
            }
        }

        Slot::Leader(guard) => {
            let is_get = request.method() == Method::GET;
            let generation = state.page_cache.generation();

            let response = next.run(request).await;
            let response = store(&state, &key, kind, &options, is_get, generation, response).await;

            drop(guard);
            response
        }
    }
}

fn cache_key(state: &AppState, request: &Request) -> Option<(CacheKey, PageKind, ViewOptions)> {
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

    let blog = is_blog_host(state, request);
    let path = request.uri().path();
    let kind = PageKind::classify(path, &state.forums(), blog);

    if kind == PageKind::Other {
        return None;
    }

    let site = if blog { Site::Blog } else { Site::Forum };
    let key = CacheKey::new(site, path, &options.variant(kind.dims()))?;

    Some((key, kind, options.clone()))
}

async fn cached_response(state: &AppState, key: &CacheKey, gzip: bool) -> Option<Response> {
    let page = state.page_cache.get(key).await?;
    respond(page, gzip)
}

fn respond(page: CachedPage, gzip: bool) -> Option<Response> {
    let content_type = HeaderValue::from_str(&page.content_type).ok()?;

    let mut response = if gzip {
        let mut response = Body::from(page.body).into_response();

        response
            .headers_mut()
            .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));

        response
    } else {
        let mut body = Vec::new();
        GzDecoder::new(page.body.as_slice()).read_to_end(&mut body).ok()?;
        Body::from(body).into_response()
    };

    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(header::VARY, VARY);
    headers.insert(header::HeaderName::from_static("x-cache"), header::HeaderValue::from_static("hit"));

    response.extensions_mut().insert(Anonymous);

    Some(response)
}

async fn store(
    state: &AppState,
    key: &CacheKey,
    kind: PageKind,
    options: &ViewOptions,
    is_get: bool,
    generation: u64,
    response: Response,
) -> Response {
    let (mut parts, body) = response.into_parts();

    let Some(marker) = parts.extensions.remove::<Cacheable>() else {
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

    match compress(&bytes) {
        Ok(compressed) => {
            state
                .page_cache
                .store(key, content_type, &compressed, marker.ttl, generation)
                .await;
        }

        Err(e) => tracing::warn!(error = ?e, ?key, "could not compress page for page cache"),
    }

    Response::from_parts(parts, Body::from(bytes))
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
