use axum::debug_handler;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use cf_domains::settings::SortThreads;
use cf_domains::threads::Thread;
use cf_domains::visibility::Deleted;
use cf_domains::{AppState, paths as domain_paths};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::thread_queries::base_query;
use crate::views::feeds::{atom_index_feed, rss_index_feed};
use crate::{blog, helpers};

const ATOM_CONTENT_TYPE: &str = "application/atom+xml; charset=utf-8";
const RSS_CONTENT_TYPE: &str = "application/rss+xml; charset=utf-8";

#[debug_handler]
pub async fn legacy(ctx: Ctx) -> Result<Response, WebError> {
    let forum = blog::blog_forum(&ctx)?;
    let url = domain_paths::blog_rss_url(&ctx.config, &forum).ok_or(WebError::NotFound)?;

    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &url))
}

#[debug_handler]
pub async fn atom(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let threads = feed_threads(&state, &ctx).await?;
    let xml = atom_index_feed(&ctx, &threads)?;
    let response = ([(header::CONTENT_TYPE, ATOM_CONTENT_TYPE)], xml).into_response();

    Ok(blog::cacheable(&ctx, response, false))
}

#[debug_handler]
pub async fn rss(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let threads = feed_threads(&state, &ctx).await?;
    let xml = rss_index_feed(&ctx, &threads)?;
    let response = ([(header::CONTENT_TYPE, RSS_CONTENT_TYPE)], xml).into_response();

    Ok(blog::cacheable(&ctx, response, false))
}

async fn feed_threads(state: &AppState, ctx: &Ctx) -> Result<Vec<Thread>, WebError> {
    blog::blog_forum(ctx)?;

    let threads = base_query(ctx)
        .deleted(Deleted::Hide)
        .include_archived(false)
        .order(SortThreads::Descending)
        .sticky_on_top(false)
        .with_messages(true)
        .fetch_all(&state.pool)
        .await?;

    Ok(threads)
}
