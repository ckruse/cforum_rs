use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::http::{HeaderValue, header};
use axum::middleware::{from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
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
use tower_sessions::{CachingSessionStore, SessionManagerLayer, SessionStore};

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
mod search_filter;
mod session_store;
mod spam;
mod thread_queries;
mod url_flags;
mod view_options;
mod views;

pub use moka_store::MokaStore;
pub use session_store::PostgresStore;

use crate::error::WebError;

const CACHE_LONG: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");
pub(crate) const SESSION_COOKIE: &str = "cforum_session";

pub fn routes<S>(state: AppState, store: S) -> Router
where
    S: SessionStore + Clone,
{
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

    let login_limit = from_fn_with_state(state.limits.login_ip.clone(), middlewares::rate_limit::by_ip);
    let register_limit = from_fn_with_state(state.limits.register_ip.clone(), middlewares::rate_limit::by_ip);
    let confirm_limit = from_fn_with_state(state.limits.register_confirm_ip.clone(), middlewares::rate_limit::by_ip);
    let resend_limit = from_fn_with_state(state.limits.register_resend_ip.clone(), middlewares::rate_limit::by_ip);
    let reset_limit = from_fn_with_state(state.limits.password_reset_ip.clone(), middlewares::rate_limit::by_ip);
    let reset_confirm_limit =
        from_fn_with_state(state.limits.password_confirm_ip.clone(), middlewares::rate_limit::by_ip);

    let app = Router::new()
        .route("/", get(controllers::portal::index))
        .route("/ws", get(live::socket))
        .route("/login", get(controllers::sessions::new).post(controllers::sessions::create.layer(login_limit)))
        .route("/logout", post(controllers::sessions::logout))
        .route(
            "/register/new",
            get(controllers::users::register::new).post(controllers::users::register::create.layer(register_limit)),
        )
        .route("/register/success", get(controllers::users::register::created))
        .route(
            "/register/confirm",
            get(controllers::users::register::show_confirm)
                .post(controllers::users::register::confirm.layer(confirm_limit)),
        )
        .route(
            "/register/resend",
            get(controllers::users::register::new_resend)
                .post(controllers::users::register::resend.layer(resend_limit)),
        )
        .route(
            "/passwords/change",
            get(controllers::users::passwords::show_change).post(controllers::users::passwords::change),
        )
        .route(
            "/passwords/reset",
            get(controllers::users::passwords::new).post(controllers::users::passwords::create.layer(reset_limit)),
        )
        .route(
            "/passwords/confirm",
            get(controllers::users::passwords::edit)
                .post(controllers::users::passwords::update.layer(reset_confirm_limit)),
        )
        .nest(
            "/users",
            Router::new()
                .route("/", get(controllers::users::index))
                .route("/deletion-started", get(controllers::users::deletion::started))
                .route("/confirm-email", get(controllers::users::profile::confirm_email))
                .route("/{id}", get(controllers::users::show))
                .route(
                    "/{id}/delete",
                    get(controllers::users::deletion::confirm).post(controllers::users::deletion::delete),
                )
                .route("/{id}/edit", get(controllers::users::profile::edit).post(controllers::users::profile::update))
                .route(
                    "/{id}/avatar",
                    post(controllers::users::avatar::upload)
                        .layer(DefaultBodyLimit::max(cf_domains::media::BODY_LIMIT)),
                )
                .route("/{id}/avatar/delete", post(controllers::users::avatar::delete))
                .route("/{id}/messages", get(controllers::users::messages))
                .route("/{id}/scores", get(controllers::users::scores))
                .route("/{id}/votes", get(controllers::users::votes)),
        )
        .route("/__rewrite/m/{id}", get(controllers::url_rewrite::message))
        .route("/__rewrite/t/{tid}/m/{mid}", get(controllers::url_rewrite::old_message))
        .route("/archiv", get(controllers::url_rewrite::archive))
        .route("/archiv/{year}", get(controllers::url_rewrite::archive_year))
        .route("/archiv/{year}/{part}", get(controllers::url_rewrite::archive_year_part))
        .route("/archiv/{year}/{month}/{thread}", get(controllers::url_rewrite::archive_month_thread))
        .route("/invisible", get(controllers::invisible_threads::index))
        .route("/interesting", get(controllers::marked::interesting))
        .route("/subscriptions", get(controllers::marked::subscriptions))
        .route("/notifications", get(controllers::notifications::index))
        .route("/notifications/batch", post(controllers::notifications::batch))
        .route("/notifications/{id}", get(controllers::notifications::show))
        .route("/notifications/{id}/unread", post(controllers::notifications::unread))
        .route("/notifications/{id}/delete", post(controllers::notifications::delete))
        .nest(
            "/api",
            Router::new()
                .route("/users", get(controllers::api::users))
                .route("/preview", post(controllers::api::preview))
                .route("/tags", get(controllers::api::tags))
                .route("/cites/{id}/vote", post(controllers::api::vote_cite))
                .route(
                    "/images",
                    post(controllers::api::upload_image).layer(DefaultBodyLimit::max(cf_domains::media::BODY_LIMIT)),
                ),
        )
        .route("/images", get(controllers::images::index))
        .route("/images/{filename}", get(controllers::images::show))
        .route("/images/{id}/details", get(controllers::images::details))
        .route("/images/{id}/delete", get(controllers::images::delete_confirm).post(controllers::images::delete))
        .route("/mails", get(controllers::mails::index).post(controllers::mails::create))
        .route("/mails/new", get(controllers::mails::new))
        .route("/mails/{thread_id}", get(controllers::mails::show))
        .route("/mails/{thread_id}/delete", post(controllers::mails::delete_thread))
        .route("/mails/{thread_id}/{id}/unread", post(controllers::mails::unread))
        .route("/mails/{thread_id}/{id}/delete", post(controllers::mails::delete))
        .route("/help", get(controllers::help::index))
        .route("/search", get(controllers::search::index))
        .route("/badges", get(controllers::badges::index))
        .route("/badges/{slug}", get(controllers::badges::show))
        .nest(
            "/tags",
            Router::new()
                .route("/", get(controllers::tags::index).post(controllers::tags::create))
                .route("/new", get(controllers::tags::new))
                .route("/{name}", get(controllers::tags::show))
                .route("/{name}/delete", post(controllers::tags::delete))
                .route("/{name}/merge", get(controllers::tags::edit_merge).post(controllers::tags::merge))
                .route("/{name}/edit", get(controllers::tags::edit).post(controllers::tags::update))
                .route("/{name}/feed.atom", get(controllers::tags::feed))
                .route(
                    "/{name}/synonyms/new",
                    get(controllers::tags::new_synonym).post(controllers::tags::create_synonym),
                )
                .route(
                    "/{name}/synonyms/{id}/edit",
                    get(controllers::tags::edit_synonym).post(controllers::tags::update_synonym),
                )
                .route("/{name}/synonyms/{id}/delete", post(controllers::tags::delete_synonym)),
        )
        .nest(
            "/cites",
            Router::new()
                .route("/", get(controllers::cites::index).post(controllers::cites::create))
                .route("/new", get(controllers::cites::new))
                .route("/voting", get(controllers::cites::index_voting))
                .route("/{id}", get(controllers::cites::show).post(controllers::cites::update))
                .route("/{id}/edit", get(controllers::cites::edit))
                .route("/{id}/vote", post(controllers::cites::vote))
                .route("/{id}/delete", get(controllers::cites::delete_confirm).post(controllers::cites::delete)),
        )
        .nest(
            "/moderation",
            Router::new()
                .route("/", get(controllers::moderation_queue::index))
                .route("/open", get(controllers::moderation_queue::index_open))
                .route("/{id}", get(controllers::moderation_queue::show).post(controllers::moderation_queue::update)),
        )
        .nest(
            "/admin",
            Router::new()
                .route("/", get(controllers::admin::show))
                .route("/page-cache", post(controllers::admin::reset_page_cache))
                .route("/audit", get(controllers::admin::audit::index))
                .route("/settings", get(controllers::admin::settings::edit).post(controllers::admin::settings::update))
                .route("/new-profiles", get(controllers::admin::new_profiles::index))
                .nest(
                    "/users",
                    Router::new()
                        .route("/", get(controllers::admin::users::index).post(controllers::admin::users::create))
                        .route("/new", get(controllers::admin::users::new))
                        .route(
                            "/{id}/edit",
                            get(controllers::admin::users::edit).post(controllers::admin::users::update),
                        )
                        .route(
                            "/{id}/delete",
                            get(controllers::admin::users::delete_confirm).post(controllers::admin::users::delete),
                        )
                        .route("/{id}/badges", post(controllers::admin::users::grant_badge))
                        .route("/{id}/badges/{badge_user_id}/active", post(controllers::admin::users::set_badge_active))
                        .route("/{id}/badges/{badge_user_id}/delete", post(controllers::admin::users::revoke_badge)),
                )
                .nest(
                    "/forums",
                    Router::new()
                        .route("/", get(controllers::admin::forums::index).post(controllers::admin::forums::create))
                        .route("/new", get(controllers::admin::forums::new))
                        .route(
                            "/{id}/edit",
                            get(controllers::admin::forums::edit).post(controllers::admin::forums::update),
                        )
                        .route(
                            "/{id}/delete",
                            get(controllers::admin::forums::delete_confirm).post(controllers::admin::forums::delete),
                        )
                        .route(
                            "/{id}/settings",
                            get(controllers::admin::settings::edit_forum)
                                .post(controllers::admin::settings::update_forum),
                        ),
                )
                .nest(
                    "/groups",
                    Router::new()
                        .route("/", get(controllers::admin::groups::index).post(controllers::admin::groups::create))
                        .route("/new", get(controllers::admin::groups::new))
                        .route(
                            "/{id}/edit",
                            get(controllers::admin::groups::edit).post(controllers::admin::groups::update),
                        )
                        .route(
                            "/{id}/delete",
                            get(controllers::admin::groups::delete_confirm).post(controllers::admin::groups::delete),
                        ),
                )
                .nest(
                    "/badges",
                    Router::new()
                        .route("/", get(controllers::admin::badges::index).post(controllers::admin::badges::create))
                        .route("/new", get(controllers::admin::badges::new))
                        .route(
                            "/{id}/edit",
                            get(controllers::admin::badges::edit).post(controllers::admin::badges::update),
                        )
                        .route(
                            "/{id}/delete",
                            get(controllers::admin::badges::delete_confirm).post(controllers::admin::badges::delete),
                        ),
                )
                .nest(
                    "/badge-groups",
                    Router::new()
                        .route(
                            "/",
                            get(controllers::admin::badge_groups::index).post(controllers::admin::badge_groups::create),
                        )
                        .route("/new", get(controllers::admin::badge_groups::new))
                        .route(
                            "/{id}/edit",
                            get(controllers::admin::badge_groups::edit).post(controllers::admin::badge_groups::update),
                        )
                        .route(
                            "/{id}/delete",
                            get(controllers::admin::badge_groups::delete_confirm)
                                .post(controllers::admin::badge_groups::delete),
                        ),
                ),
        )
        .nest(
            "/all",
            Router::new()
                .route("/", get(controllers::threads::index))
                .route("/unanswered", get(controllers::threads::unanswered))
                .route("/threads/{id}/entry", get(controllers::threads::entry))
                .route("/archive", get(controllers::archive::years))
                .route("/stats", get(controllers::stats::index))
                .route("/feeds/atom", get(controllers::feeds::atom_index))
                .route("/feeds/atom/{thread_id}", get(controllers::feeds::atom_show))
                .route("/feeds/rss", get(controllers::feeds::rss_index))
                .route("/feeds/rss/{thread_id}", get(controllers::feeds::rss_show))
                .route("/new", get(controllers::threads::new).post(controllers::threads::create))
                .route("/mark-all-read", post(controllers::messages::mark_all_read))
                .route("/{year}", get(controllers::archive::months))
                .route("/{year}/{month}", get(controllers::archive::threads))
                .nest(
                    "/{year}/{month}/{day}/{slug}",
                    Router::new()
                        .route("/", get(controllers::threads::show_thread))
                        .route("/{mid}", get(controllers::threads::show))
                        .route("/{mid}/new", get(controllers::messages::new).post(controllers::messages::create))
                        .route("/{mid}/edit", get(controllers::messages::edit).post(controllers::messages::update))
                        .route("/{mid}/versions", get(controllers::messages::versions))
                        .route("/{mid}/versions/{version_id}/delete", post(controllers::messages::delete_version))
                        .route("/{mid}/subscribe", post(controllers::messages::subscribe))
                        .route("/{mid}/unsubscribe", post(controllers::messages::unsubscribe))
                        .route("/{mid}/interesting", post(controllers::messages::interesting))
                        .route("/{mid}/boring", post(controllers::messages::boring))
                        .route("/{mid}/unread", post(controllers::messages::unread))
                        .route("/{mid}/upvote", post(controllers::messages::upvote))
                        .route("/{mid}/downvote", post(controllers::messages::downvote))
                        .route("/{mid}/accept", post(controllers::messages::accept))
                        .route("/{mid}/unaccept", post(controllers::messages::unaccept))
                        .route("/{mid}/retag", get(controllers::messages::edit_tags).post(controllers::messages::retag))
                        .route(
                            "/{mid}/delete",
                            get(controllers::messages::delete_confirm).post(controllers::messages::delete),
                        )
                        .route("/{mid}/restore", post(controllers::messages::restore))
                        .route(
                            "/{mid}/no-answer",
                            get(controllers::messages::no_answer_confirm).post(controllers::messages::no_answer),
                        )
                        .route(
                            "/{mid}/flag",
                            get(controllers::messages::flag_confirm).post(controllers::messages::flag),
                        )
                        .route("/{mid}/answer", post(controllers::messages::answer))
                        .route(
                            "/{mid}/split",
                            get(controllers::messages::split_confirm).post(controllers::messages::split),
                        )
                        .route("/open", post(controllers::threads::open))
                        .route("/close", post(controllers::threads::close))
                        .route("/sticky", post(controllers::threads::sticky))
                        .route("/unsticky", post(controllers::threads::unsticky))
                        .route("/no-archive", post(controllers::threads::no_archive))
                        .route("/do-archive", post(controllers::threads::do_archive))
                        .route("/move", get(controllers::threads::move_form).post(controllers::threads::move_thread))
                        .route("/hide", post(controllers::threads::hide))
                        .route("/unhide", post(controllers::threads::unhide))
                        .route("/mark-read", post(controllers::threads::mark_read)),
                ),
        )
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
