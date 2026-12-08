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

use std::path::Path;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use cf_core::CoreError;
use cf_domains::AppState;
use cf_domains::paths::asset_version;
use sqlx::PgPool;
use tower::ServiceBuilder;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;
use tower_http::trace::TraceLayer;
use tower_sessions::cookie::SameSite;
use tower_sessions::{CachingSessionStore, SessionManagerLayer};

mod frontend_errors;
mod live;

pub use cf_web_base::{DynSessionStore, MokaStore, PostgresStore, assets};
use cf_web_base::{SESSION_COOKIE, error, middlewares, telemetry, thread_queries, views};

use crate::error::WebError;

const CACHE_LONG: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");
const CACHE_REVALIDATE: HeaderValue = HeaderValue::from_static("no-cache");

async fn asset_cache(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let file = request.uri().path().trim_start_matches('/');
    let requested = request
        .uri()
        .query()
        .and_then(|query| query.split('&').find_map(|pair| pair.strip_prefix("v=")));

    let current = requested.and_then(|_| asset_version(&state.config, file));
    let versioned = requested.is_some() && requested == current.as_deref();

    let mut response = next.run(request).await;
    let status = response.status();

    if status.is_success() || status == StatusCode::NOT_MODIFIED {
        let value = if versioned { CACHE_LONG } else { CACHE_REVALIDATE };
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }

    response
}

async fn long_cache(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let status = response.status();

    if status.is_success() || status == StatusCode::NOT_MODIFIED {
        response.headers_mut().insert(header::CACHE_CONTROL, CACHE_LONG);
    }

    response
}

async fn utf8_charset(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;

    let value = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .filter(|value| value.starts_with("text/") && !value.to_ascii_lowercase().contains("charset"))
        .and_then(|value| HeaderValue::from_str(&format!("{value}; charset=utf-8")).ok());

    if let Some(value) = value {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }

    response
}

pub fn routes(state: AppState, store: DynSessionStore) -> Result<Router, reqwest::Error> {
    let mut sessions = SessionManagerLayer::new(store)
        .with_name(SESSION_COOKIE)
        .with_secure(state.config.secure_cookies)
        .with_http_only(true)
        .with_same_site(SameSite::Lax);

    if let Some(domain) = &state.config.cookie_domain {
        sessions = sessions.with_domain(domain.clone());
    }

    let bundles = |dir: &str| {
        ServiceBuilder::new()
            .layer(from_fn(long_cache))
            .service(ServeDir::new(state.config.static_dir.join(dir)))
    };

    let live_limit = from_fn_with_state(state.limits.live_connect_ip.clone(), middlewares::rate_limit::by_ip);

    let uploads = |dir: &Path| {
        ServiceBuilder::new()
            .layer(from_fn(long_cache))
            .service(ServeDir::new(dir))
    };

    let app = Router::new()
        .route("/ws", get(live::socket).layer(live_limit))
        .merge(cf_web_users::router(&state))
        .merge(cf_web_forum::router())
        .merge(cf_web_blog::router())
        .nest("/__blog/{year}/{month}/{day}/{slug}", cf_web_forum::message_actions_router())
        .merge(cf_web_community::router(&state))
        .merge(cf_web_admin::router())
        .route_layer(from_fn(telemetry::record_route))
        .fallback(not_found)
        .with_state(state.clone())
        .layer(from_fn_with_state(state.clone(), middlewares::csrf::protect))
        .layer(from_fn_with_state(state.clone(), middlewares::last_visit::update))
        .layer(from_fn_with_state(state.clone(), middlewares::context::load));

    let rewritten = ServiceBuilder::new()
        .layer(from_fn_with_state(state.clone(), middlewares::redirections::redirect))
        .layer(from_fn_with_state(state.clone(), middlewares::url_rewrite::forum_slug))
        .layer(from_fn(middlewares::url_rewrite::legacy))
        .service(app);

    let assets = Router::new()
        .nest_service("/assets/css", bundles("css"))
        .nest_service("/assets/js", bundles("js"))
        .nest_service("/assets/media", bundles("media"))
        .nest_service(
            "/assets",
            ServiceBuilder::new()
                .layer(from_fn_with_state(state.clone(), asset_cache))
                .service(ServeDir::new(state.config.static_dir.clone())),
        )
        .route_service("/favicon.ico", ServeFile::new(state.config.static_dir.join("favicon.ico")))
        .route_service(
            "/sw.js",
            SetResponseHeader::overriding(
                ServeFile::new(state.config.static_dir.join("sw.js")),
                header::CACHE_CONTROL,
                CACHE_REVALIDATE,
            ),
        )
        .route_service("/robots.txt", ServeFile::new(state.config.static_dir.join("robots.txt")))
        .route_service("/humans.txt", ServeFile::new(state.config.static_dir.join("humans.txt")))
        .layer(from_fn(utf8_charset));

    let mut dynamic = Router::new();

    if let Some(key) = &state.config.appsignal_frontend_key {
        dynamic = dynamic.route("/__errors", frontend_errors::route(&state, key)?);
    }

    let dynamic = dynamic
        .fallback_service(rewritten)
        .layer(from_fn_with_state(state.clone(), middlewares::remember_me::sign_in))
        .layer(sessions)
        .layer(tower_cookies::CookieManagerLayer::new())
        .layer(from_fn_with_state(state.clone(), middlewares::page_cache::serve))
        .layer(from_fn_with_state(state.clone(), middlewares::url_rewrite::host_forum))
        .layer(from_fn(middlewares::view_options::load))
        .layer(from_fn_with_state(state.clone(), middlewares::client_ip::extract))
        .layer(from_fn(middlewares::url_rewrite::trailing_slash));

    Ok(Router::new()
        .merge(assets)
        .nest_service("/uploads/users/avatars", uploads(&state.config.avatar_dir))
        .nest_service("/uploads/thumbnails", uploads(&state.config.thumbnail_dir))
        .fallback_service(dynamic)
        .layer(PropagateRequestIdLayer::new(header::HeaderName::from_static(telemetry::REQUEST_ID_HEADER)))
        .layer(CatchPanicLayer::new())
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(telemetry::make_span)
                .on_response(telemetry::on_response),
        )
        .layer(SetRequestIdLayer::new(header::HeaderName::from_static(telemetry::REQUEST_ID_HEADER), MakeRequestUuid))
        .layer(
            CompressionLayer::new()
                .compress_when(DefaultPredicate::new().and(NotForContentType::const_new("application/zip"))),
        )
        .layer(from_fn_with_state(state.clone(), middlewares::security_headers::set_headers)))
}

pub fn setup_session_stores(
    pool: &PgPool,
) -> Result<(CachingSessionStore<MokaStore, PostgresStore>, PostgresStore), CoreError> {
    let postgres_store = PostgresStore::new(pool.clone());
    let caching_store = CachingSessionStore::new(MokaStore::new(10_000), postgres_store.clone());

    Ok((caching_store, postgres_store))
}

async fn not_found() -> Response {
    WebError::NotFound.into_response()
}
