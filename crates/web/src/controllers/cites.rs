use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::Form as HtmlForm;
use cf_core::validations::FieldErrors;
use cf_domains::cites::{self, CiteInput, CiteQuery, CiteVoteType, DEFAULT_CITES_LIMIT, NewCite};
use cf_domains::policies::{CreateCite, Policy, VoteCite};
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
use crate::views::subnav::{NavLink, PageNav, Subnav};

#[derive(Template, WebTemplate)]
#[template(path = "cites/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    cites: Vec<CiteView>,
    page_links: Vec<PageLink>,
    subnav: Subnav,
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
        subnav: subnav(&ctx),
        ctx,
    })
}

fn subnav(ctx: &Ctx) -> Subnav {
    let mut actions = Vec::new();

    if CreateCite::new(ctx.actor()).allowed() {
        actions.push(NavLink::new("neues Zitat vorschlagen", domain_paths::new_cite_url(&ctx.config)));
    }

    if ctx.current_user.is_some() {
        actions.push(NavLink::new("Zitate bewerten", domain_paths::cites_voting_url(&ctx.config)));
    }

    Subnav::build(
        ctx,
        PageNav {
            actions,
            ..PageNav::default()
        },
    )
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

#[derive(Template, WebTemplate)]
#[template(path = "cites/show.html.j2")]
struct ShowTpl {
    ctx: Ctx,
    title: String,
    cite: CiteView,
    subnav: Subnav,
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, Path(cite_id): Path<i64>) -> Result<Response, WebError> {
    let cite = CiteQuery::new()
        .cite_id(cite_id)
        .user_id(ctx.current_user.as_ref().map(|u| u.user_id))
        .with_votes(true)
        .with_users(true)
        .with_message(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let current_url = domain_paths::cite_url(&ctx.config, cite.cite_id);

    Ok(ShowTpl {
        title: format!("Zitat #{}", cite.cite_id),
        cite: cite_view(&ctx, cite, &current_url),
        subnav: subnav(&ctx),
        ctx,
    }
    .into_response())
}

#[derive(Debug, Deserialize)]
pub struct CiteForm {
    #[serde(default, deserialize_with = "detrim::string")]
    url: String,
    #[serde(default, deserialize_with = "detrim::string")]
    author: String,
    #[serde(default, deserialize_with = "detrim::string")]
    cite: String,
}

impl From<CiteForm> for CiteInput {
    fn from(form: CiteForm) -> Self {
        CiteInput {
            url: form.url,
            author: form.author,
            cite: form.cite,
        }
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "cites/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: &'static str,
    action_url: String,
    cancel_url: String,
    submit: &'static str,
    input: CiteInput,
    max_length: i64,
    errors: FieldErrors,
}

impl FormTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("cite_{name}")
    }

    fn cite_attributes(&self) -> String {
        if self.max_length > 0 {
            format!("maxlength=\"{}\" required", self.max_length)
        } else {
            "required".to_owned()
        }
    }
}

fn new_form(ctx: Ctx, input: CiteInput, errors: FieldErrors) -> FormTpl {
    FormTpl {
        title: "Neues Zitat vorschlagen",
        action_url: domain_paths::cites_url(&ctx.config),
        cancel_url: domain_paths::cites_url(&ctx.config),
        submit: "Zitat vorschlagen",
        max_length: ctx.settings.max_message_length.unwrap_or_default(),
        ctx,
        input,
        errors,
    }
}

#[debug_handler(state = AppState)]
pub async fn new(_user: CurrentUser, ctx: Ctx) -> Result<Response, WebError> {
    CreateCite::new(ctx.actor()).check()?;

    Ok(new_form(ctx, CiteInput::default(), FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    session: Session,
    HtmlForm(form): HtmlForm<CiteForm>,
) -> Result<Response, WebError> {
    CreateCite::new(ctx.actor()).check()?;

    let input = CiteInput::from(form);
    let forum_ids = ctx.visible_forums.iter().map(|f| f.forum_id).collect::<Vec<_>>();
    let (errors, source) = cites::validate(&input, &ctx.config, &ctx.settings, &forum_ids, &state.pool).await?;

    if !errors.is_empty() {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, new_form(ctx, input, errors)).into_response());
    }

    let new_cite = NewCite {
        input,
        creator: user.username.clone(),
        creator_user_id: user.user_id,
        source,
    };

    let mut conn = state.pool.acquire().await?;
    let cite = cites::create(&new_cite, &mut conn).await?;

    session
        .insert("flash", "Das Zitat wurde erfolgreich vorgeschlagen.")
        .await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &domain_paths::cite_url(&ctx.config, cite.cite_id)))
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
