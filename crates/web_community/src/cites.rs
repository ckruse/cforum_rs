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

use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Json, debug_handler};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::cites::{self, Cite, CiteChanges, CiteInput, CiteQuery, CiteVoteType, DEFAULT_CITES_LIMIT, NewCite};
use cf_domains::policies::{CreateCite, DeleteCite, EditCite, Policy, VoteCite};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::return_url::return_url;
use crate::view_options::ViewOptions;
use crate::views::cites::{CiteView, cite_view, vote_result};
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
            forum_current: false,
            readmode_toggle: None,
            sort_links: Vec::new(),
            view_all_base: None,
            archive: false,
            mark_all_read: None,
            read_toggle: None,
        },
    )
}

#[derive(Debug, Deserialize)]
pub struct VoteForm {
    r#type: CiteVoteType,
    #[serde(default)]
    return_to: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    withdraw: bool,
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
    let cite = cites::get_cite(cite_id, &state.pool).await?.ok_or(WebError::NotFound)?;

    VoteCite::new(ctx.actor(), &cite).check()?;

    let flash = if form.withdraw {
        cites::withdraw_vote(cite.cite_id, user.user_id, form.r#type, &state.pool).await?;
        "Die Bewertung wurde zurückgenommen."
    } else {
        cites::vote(cite.cite_id, user.user_id, form.r#type, &state.pool).await?;
        "Die Bewertung wurde gespeichert."
    };

    if helpers::wants_json(&headers) {
        let cite = CiteQuery::new()
            .cite_id(cite_id)
            .with_votes(true)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        return Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(vote_result(&ctx, &cite))).into_response());
    }

    session.insert("flash", flash).await?;

    let fallback = domain_paths::cites_voting_url(&ctx.config);
    let anchor = format!("cite-{cite_id}");
    let target =
        return_url(&ctx.config, &ctx.visible_forums, &headers, form.return_to.as_deref(), &fallback, Some(&anchor));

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
    #[serde(default, deserialize_with = "detrim::string")]
    creator: String,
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
    title: String,
    action_url: String,
    cancel_url: String,
    submit: &'static str,
    input: CiteInput,
    creator: Option<String>,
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

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        [
            ("url", "URL"),
            ("author", "Autor"),
            ("creator", "Eingereicht von"),
            ("cite", "Zitat"),
        ]
        .into_iter()
        .filter(|(name, _)| !self.errors.get(name).is_empty())
        .collect()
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
        title: "Neues Zitat vorschlagen".to_owned(),
        action_url: domain_paths::cites_url(&ctx.config),
        cancel_url: domain_paths::cites_url(&ctx.config),
        submit: "Zitat vorschlagen",
        max_length: ctx.settings.max_message_length.unwrap_or_default(),
        ctx,
        input,
        creator: None,
        errors,
    }
}

fn edit_form(ctx: Ctx, cite: &Cite, input: CiteInput, creator: String, errors: FieldErrors) -> FormTpl {
    FormTpl {
        title: format!("Zitat #{} bearbeiten", cite.cite_id),
        action_url: domain_paths::cite_url(&ctx.config, cite.cite_id),
        cancel_url: domain_paths::cite_url(&ctx.config, cite.cite_id),
        submit: "Zitat speichern",
        max_length: ctx.settings.max_message_length.unwrap_or_default(),
        ctx,
        input,
        creator: Some(creator),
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
    Form(form): Form<CiteForm>,
) -> Result<Response, WebError> {
    CreateCite::new(ctx.actor()).check()?;

    let forum_ids = ctx.visible_forums.iter().map(|f| f.forum_id).collect::<Vec<_>>();
    let new_cite = NewCite {
        input: CiteInput::from(form),
        creator: user.username.clone(),
        creator_user_id: user.user_id,
    };

    let mut conn = state.pool.acquire().await?;

    let cite = match cites::create(&new_cite, &ctx.config, &ctx.settings, &forum_ids, &mut conn).await {
        Ok(cite) => cite,

        Err(CoreError::Validation(errors)) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, new_form(ctx, new_cite.input, errors)).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    let cite_id = cite.cite_id;

    session
        .insert("flash", "Das Zitat wurde erfolgreich vorgeschlagen.")
        .await?;

    Ok(Redirect::to(&domain_paths::cite_url(&ctx.config, cite_id)).into_response())
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    _user: CurrentUser,
    ctx: Ctx,
    Path(cite_id): Path<i64>,
) -> Result<Response, WebError> {
    let cite = cites::get_cite(cite_id, &state.pool).await?.ok_or(WebError::NotFound)?;

    EditCite::new(ctx.actor()).check()?;

    let input = CiteInput {
        url: cite.url.clone(),
        author: cite.author.clone(),
        cite: cite.cite.clone(),
    };
    let creator = cite.creator.clone().unwrap_or_default();

    Ok(edit_form(ctx, &cite, input, creator, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    session: Session,
    Path(cite_id): Path<i64>,
    Form(form): Form<CiteForm>,
) -> Result<Response, WebError> {
    let cite = cites::get_cite(cite_id, &state.pool).await?.ok_or(WebError::NotFound)?;

    EditCite::new(ctx.actor()).check()?;

    let CiteForm {
        url,
        author,
        cite: text,
        creator,
    } = form;
    let input = CiteInput {
        url,
        author,
        cite: text,
    };
    let forum_ids = ctx.visible_forums.iter().map(|f| f.forum_id).collect::<Vec<_>>();
    let changes = CiteChanges { input, creator };

    let mut conn = state.pool.acquire().await?;

    match cites::update(&cite, &changes, user.user_id, &ctx.config, &ctx.settings, &forum_ids, &mut conn).await {
        Ok(_) => {}

        Err(CoreError::Validation(errors)) => {
            let form = edit_form(ctx, &cite, changes.input, changes.creator, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session
        .insert("flash", "Das Zitat wurde erfolgreich gespeichert.")
        .await?;

    Ok(Redirect::to(&domain_paths::cite_url(&ctx.config, cite.cite_id)).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "cites/confirm_delete.html.j2")]
struct ConfirmDeleteTpl {
    ctx: Ctx,
    title: String,
    cite_id: i64,
    action_url: String,
    cancel_url: String,
    return_to: String,
}

#[derive(Debug, Deserialize)]
pub struct DeleteForm {
    #[serde(flatten)]
    confirm: ConfirmInput,
    #[serde(default)]
    return_to: Option<String>,
}

fn confirm_page(ctx: Ctx, cite: &Cite, return_to: String) -> Response {
    ConfirmDeleteTpl {
        title: format!("Zitat #{} löschen", cite.cite_id),
        cite_id: cite.cite_id,
        action_url: domain_paths::delete_cite_url(&ctx.config, cite.cite_id),
        cancel_url: domain_paths::cite_url(&ctx.config, cite.cite_id),
        return_to,
        ctx,
    }
    .into_response()
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    session: Session,
    headers: HeaderMap,
    Path(cite_id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Result<Response, WebError> {
    let cite = cites::get_cite(cite_id, &state.pool).await?.ok_or(WebError::NotFound)?;

    DeleteCite::new(ctx.actor()).check()?;

    let fallback = domain_paths::cites_url(&ctx.config);

    if !form.confirm.confirmed() {
        let return_to =
            return_url(&ctx.config, &ctx.visible_forums, &headers, form.return_to.as_deref(), &fallback, None);
        return Ok(confirm_page(ctx, &cite, return_to));
    }

    let mut conn = state.pool.acquire().await?;
    cites::delete(&cite, user.user_id, &mut conn).await?.apply(&state).await;

    session.insert("flash", "Das Zitat wurde gelöscht.").await?;

    let target = return_url(&ctx.config, &ctx.visible_forums, &headers, form.return_to.as_deref(), &fallback, None);

    Ok(Redirect::to(&target).into_response())
}
