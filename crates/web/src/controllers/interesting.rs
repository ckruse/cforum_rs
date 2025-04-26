use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::response::IntoResponse;
use cf_domains::{AppState, messages, paths as domain_paths, tags, threads};

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::thread_queries::visibility;
use crate::view_options::ViewOptions;
use crate::views::subnav::Subnav;
use crate::views::threads::ThreadListBuilder;

#[derive(Template, WebTemplate)]
#[template(path = "interesting/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    headers: Vec<String>,
    page_links: Vec<PageLink>,
    subnav: Subnav,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    CurrentUser(user): CurrentUser,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT).max(1);

    let mut conn = state.pool.acquire().await?;

    let mut interesting = messages::interesting_messages(user.user_id, &visibility(&ctx), page, per_page, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let message_ids = interesting
        .messages
        .iter()
        .map(|entry| entry.message.message_id)
        .collect::<Vec<_>>();
    let mut message_tags = tags::list_for_messages(&message_ids, &mut *conn).await?;

    for entry in &mut interesting.messages {
        entry.message.tags = message_tags.remove(&entry.message.message_id).unwrap_or_default();
    }

    let base_url = domain_paths::interesting_url(&ctx.config);
    let current_url = helpers::page_url(&base_url, &ctx.url_flags, &[], page);

    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let headers = interesting
        .messages
        .iter()
        .map(|entry| builder.message_header(&entry.thread, &entry.message, true).to_string())
        .collect();

    Ok(IndexTpl {
        title: "interessante Beiträge",
        headers,
        page_links: helpers::pagination(page, interesting.pages, &base_url, &ctx.url_flags, &[]),
        subnav: Subnav::default_for(&ctx),
        ctx,
    })
}
