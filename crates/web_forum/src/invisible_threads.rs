use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use cf_domains::settings::SortThreads;
use cf_domains::{AppState, paths as domain_paths, threads};

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::thread_queries::base_query;
use crate::view_options::ViewOptions;
use crate::views::subnav::Subnav;
use crate::views::threads::{ThreadListBuilder, ThreadView};

#[derive(Template, WebTemplate)]
#[template(path = "invisible_threads/index.html.j2")]
struct IndexTpl<'a> {
    ctx: Ctx,
    title: &'static str,
    threads: Vec<ThreadView<'a>>,
    page_links: Vec<PageLink>,
    subnav: Subnav,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    _user: CurrentUser,
) -> Result<Response, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT);

    let thread_page = base_query(&ctx)
        .hide_invisible(false)
        .only_invisible(true)
        .sticky_on_top(false)
        .order(ctx.settings.sort_threads.unwrap_or(SortThreads::NewestFirst))
        .with_tags(true)
        .fetch_page(page, Some(per_page), &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let page = page.unwrap_or(1);
    let base_url = domain_paths::invisible_url(&ctx.config);
    let current_url = helpers::page_url(&base_url, &ctx.url_flags, &[], page);

    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let thread_views = thread_page
        .threads
        .iter()
        .filter_map(|thread| builder.thread(thread))
        .collect();

    Ok(IndexTpl {
        ctx: ctx.clone(),
        title: "ausgeblendete Threads",
        threads: thread_views,
        page_links: helpers::pagination(page, thread_page.pages, &base_url, &ctx.url_flags, &[]),
        subnav: Subnav::default_for(&ctx),
    }
    .into_response())
}
