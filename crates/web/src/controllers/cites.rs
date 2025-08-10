use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::cites::{self, CiteQuery, CiteVoteType, DEFAULT_CITES_LIMIT};
use cf_domains::policies::{Policy, VoteCite};
use cf_domains::{AppState, paths as domain_paths};
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::return_url::return_url;
use crate::view_options::ViewOptions;
use crate::views::cites::{CiteView, cite_view};

#[derive(Template, WebTemplate)]
#[template(path = "cites/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    cites: Vec<CiteView>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, vopts: ViewOptions) -> Result<impl IntoResponse, WebError> {
    let base_url = domain_paths::cites_url(&ctx.config);
    let query = CiteQuery::new().archived(true);

    list(&state, ctx, &vopts, query, &base_url, "Zitate-Archiv").await
}

#[debug_handler]
pub async fn index_voting(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    _user: CurrentUser,
) -> Result<impl IntoResponse, WebError> {
    let base_url = domain_paths::cites_voting_url(&ctx.config);
    let query = CiteQuery::new().archived(false).with_votes(true);

    list(&state, ctx, &vopts, query, &base_url, "Zitate-Abstimmung").await
}

async fn list(
    state: &AppState,
    ctx: Ctx,
    vopts: &ViewOptions,
    query: CiteQuery,
    base_url: &str,
    title: &'static str,
) -> Result<IndexTpl, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let per_page = ctx.settings.pagination.unwrap_or(DEFAULT_CITES_LIMIT).max(1);

    let cite_page = query
        .user_id(ctx.current_user.as_ref().map(|u| u.user_id))
        .with_users(true)
        .with_message(true)
        .fetch_page(Some(page), per_page, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let current_url = helpers::page_url(base_url, &ctx.url_flags, &[], page);
    let page_links = helpers::pagination(page, cite_page.pages, base_url, &ctx.url_flags, &[]);
    let cites = cite_page
        .cites
        .into_iter()
        .map(|cite| cite_view(&ctx, cite, &current_url))
        .collect();

    Ok(IndexTpl {
        title,
        cites,
        page_links,
        ctx,
    })
}

#[derive(Debug, Deserialize)]
pub struct VoteForm {
    r#type: CiteVoteType,
    #[serde(default)]
    return_to: Option<String>,
}

#[debug_handler]
pub async fn vote(
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path(cite_id): Path<i64>,
    Form(form): Form<VoteForm>,
) -> Result<Response, WebError> {
    let cite = CiteQuery::new()
        .cite_id(cite_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    VoteCite::new(ctx.actor(), &cite).check()?;

    let mut conn = state.pool.acquire().await?;
    cites::vote(cite.cite_id, user.user_id, form.r#type, &mut conn).await?;

    session.insert("flash", "Die Bewertung wurde gespeichert.").await?;

    let fallback = domain_paths::cites_voting_url(&ctx.config);
    let anchor = format!("cite-{cite_id}");
    let target = return_url(&ctx.config, &headers, form.return_to.as_deref(), &fallback, Some(&anchor));

    Ok(Redirect::to(&target).into_response())
}

#[debug_handler]
pub async fn show() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn new() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn create() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn edit() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn update() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn delete_confirm() -> impl IntoResponse {
    ""
}

#[debug_handler]
pub async fn delete() -> impl IntoResponse {
    ""
}
