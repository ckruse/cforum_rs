use axum::Router;
use axum::routing::get;
use cf_domains::AppState;
use cf_web_base::{assets, error, helpers, middlewares, paths, thread_queries, view_options, views};

mod archive;
mod articles;
mod blog;
mod feeds;
mod tags;

pub fn router() -> Router<AppState> {
    Router::new().nest(
        "/__blog",
        Router::new()
            .route("/", get(articles::index))
            .route("/feed", get(feeds::legacy))
            .route("/feed/atom", get(feeds::atom))
            .route("/feed/rss", get(feeds::rss))
            .route("/archive", get(archive::years))
            .route("/tags", get(tags::index))
            .route("/tags/{slug}", get(tags::show))
            .route("/{year}/{month}", get(archive::month))
            .route("/{year}/{month}/{day}/{slug}", get(articles::show)),
    )
}
