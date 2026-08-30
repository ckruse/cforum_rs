use axum::Router;
use axum::http::{HeaderValue, header};
use axum::middleware::{from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use cf_core::CoreError;
use cf_domains::AppState;
use sqlx::PgPool;
use tower::ServiceBuilder;
use tower_http::compression::CompressionLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeader;
use tower_http::trace::TraceLayer;
use tower_sessions::cookie::SameSite;
use tower_sessions::{CachingSessionStore, SessionManagerLayer};

pub mod assets;
mod controllers;
mod csp;
mod error;
mod helpers;
mod identity;
mod live;
mod message_input;
mod middlewares;
mod moka_store;
mod page_cache;
mod paths;
mod return_url;
mod routers;
mod search_filter;
mod session_store;
mod spam;
mod thread_queries;
mod url_flags;
mod view_options;
mod views;

pub use moka_store::MokaStore;
pub use session_store::{DynSessionStore, PostgresStore};

use crate::error::WebError;

const CACHE_LONG: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");
pub(crate) const SESSION_COOKIE: &str = "cforum_session";

pub fn routes(state: AppState, store: DynSessionStore) -> Router {
    let mut sessions = SessionManagerLayer::new(store)
        .with_name(SESSION_COOKIE)
        .with_secure(state.config.secure_cookies)
        .with_http_only(true)
        .with_same_site(SameSite::Lax);

    if let Some(domain) = &state.config.cookie_domain {
        sessions = sessions.with_domain(domain.clone());
    }

    let bundles = |dir: &str| {
        SetResponseHeader::overriding(
            ServeDir::new(state.config.static_dir.join(dir)),
            header::CACHE_CONTROL,
            CACHE_LONG,
        )
    };

    let app = Router::new()
        .route("/ws", get(live::socket))
        .merge(routers::users::router(&state))
        .merge(routers::forum::router())
        .merge(routers::community::router())
        .merge(routers::admin::router())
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

    Router::new()
        .nest_service("/assets/css", bundles("css"))
        .nest_service("/assets/js", bundles("js"))
        .nest_service("/assets", ServeDir::new(state.config.static_dir.clone()))
        .nest_service(
            "/uploads",
            SetResponseHeader::overriding(
                ServeDir::new(state.config.uploads_dir.clone()),
                header::CACHE_CONTROL,
                CACHE_LONG,
            ),
        )
        .route_service("/favicon.ico", ServeFile::new(state.config.static_dir.join("images/favicon.ico")))
        .route_service("/robots.txt", ServeFile::new(state.config.static_dir.join("robots.txt")))
        .route_service("/humans.txt", ServeFile::new(state.config.static_dir.join("humans.txt")))
        .fallback_service(rewritten)
        .layer(from_fn_with_state(state.clone(), middlewares::remember_me::sign_in))
        .layer(sessions)
        .layer(tower_cookies::CookieManagerLayer::new())
        .layer(from_fn_with_state(state.clone(), middlewares::page_cache::serve))
        .layer(from_fn_with_state(state.clone(), middlewares::view_options::load))
        .layer(SetRequestIdLayer::new(header::HeaderName::from_static("x-request-id"), MakeRequestUuid))
        .layer(PropagateRequestIdLayer::new(header::HeaderName::from_static("x-request-id")))
        .layer(from_fn_with_state(state.clone(), middlewares::client_ip::extract))
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
        .layer(from_fn_with_state(state.clone(), middlewares::security_headers::set_headers))
}

pub fn setup_session_stores(
    pool: &PgPool,
) -> Result<(CachingSessionStore<MokaStore, PostgresStore>, PostgresStore), CoreError> {
    let postgres_store = session_store::PostgresStore::new(pool.clone());
    let caching_store = CachingSessionStore::new(MokaStore::new(10_000), postgres_store.clone());

    Ok((caching_store, postgres_store))
}

async fn not_found() -> Response {
    WebError::NotFound.into_response()
}
