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
use axum::debug_handler;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::redirections::{self, AdminRedirectionColumn, HTTP_STATUSES, RedirectionData, RedirectionRecord};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput, PageLink};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::view_options::ViewOptions;
use crate::views::admin::{AdminSubnav, REDIRECTION_COLUMNS, redirection_sort_headers};
use crate::views::users::SortHeader;

const REDIRECTIONS_PER_PAGE: i64 = 50;

fn redirections_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neue Weiterleitung", domain_paths::admin_new_redirection_url(&ctx.config))
}

fn edit_url(ctx: &Ctx, redirection_id: i64) -> String {
    domain_paths::admin_edit_redirection_url(&ctx.config, redirection_id)
}

fn delete_url(ctx: &Ctx, redirection_id: i64) -> String {
    domain_paths::admin_delete_redirection_url(&ctx.config, redirection_id)
}

fn index_redirect(ctx: &Ctx) -> Response {
    Redirect::to(&domain_paths::admin_redirections_url(&ctx.config)).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct IndexParams {
    #[serde(default)]
    s: String,
    #[serde(default)]
    sort: AdminRedirectionColumn,
    #[serde(default)]
    dir: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/redirections/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    term: String,
    sort: &'static str,
    descending: bool,
    total: i64,
    headers: Vec<SortHeader>,
    redirections: Vec<RedirectionRecord>,
    page_links: Vec<PageLink>,
}

impl IndexTpl {
    fn sort_options(&self) -> Vec<(&'static str, &'static str)> {
        REDIRECTION_COLUMNS
            .iter()
            .map(|&(column, label, _)| (column.as_str(), label))
            .collect()
    }

    fn edit_url(&self, redirection: &RedirectionRecord) -> String {
        edit_url(&self.ctx, redirection.redirection_id)
    }

    fn delete_url(&self, redirection: &RedirectionRecord) -> String {
        delete_url(&self.ctx, redirection.redirection_id)
    }
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    _: Admin,
    Query(params): Query<IndexParams>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let term = params.s.trim().to_owned();
    let descending = params.dir == "desc";
    let search = if term.is_empty() { None } else { Some(term.as_str()) };

    let mut conn = state.pool.acquire().await?;
    let redirections =
        redirections::list_admin_redirections(search, params.sort, descending, page, REDIRECTIONS_PER_PAGE, &mut conn)
            .await?
            .ok_or(WebError::NotFound)?;

    let dir = if descending { "desc" } else { "asc" };
    let page_links = helpers::pagination(
        page,
        redirections.pages,
        &domain_paths::admin_redirections_url(&ctx.config),
        &ctx.url_flags,
        &[("s", search), ("sort", Some(params.sort.as_str())), ("dir", Some(dir))],
    );

    Ok(IndexTpl {
        title: "Weiterleitungen verwalten",
        subnav: redirections_subnav(&ctx),
        headers: redirection_sort_headers(&ctx, &term, params.sort, descending),
        sort: params.sort.as_str(),
        descending,
        total: redirections.total,
        redirections: redirections.redirections,
        page_links,
        term,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct RedirectionForm {
    #[serde(default)]
    path: String,
    #[serde(default)]
    destination: String,
    #[serde(default)]
    http_status: String,
    #[serde(default)]
    comment: String,
}

impl From<RedirectionForm> for RedirectionData {
    fn from(form: RedirectionForm) -> Self {
        Self {
            path: form.path,
            destination: form.destination,
            http_status: form.http_status,
            comment: form.comment,
        }
    }
}

const FIELDS: [(&str, &str); 4] = [
    ("path", "Pfad"),
    ("destination", "Ziel"),
    ("http_status", "HTTP-Status"),
    ("comment", "Kommentar"),
];

struct Choice {
    value: String,
    label: &'static str,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/redirections/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    redirection: Option<RedirectionRecord>,
    action: String,
    data: RedirectionData,
    statuses: Vec<Choice>,
    errors: FieldErrors,
}

impl FormTpl {
    fn new(ctx: Ctx, redirection: Option<RedirectionRecord>, data: RedirectionData, errors: FieldErrors) -> Self {
        let (title, action) = match &redirection {
            Some(redirection) => {
                (format!("Weiterleitung „{}“ bearbeiten", redirection.path), edit_url(&ctx, redirection.redirection_id))
            }
            None => ("Neue Weiterleitung".to_owned(), domain_paths::admin_redirections_url(&ctx.config)),
        };

        let statuses = HTTP_STATUSES
            .into_iter()
            .map(|(status, label)| Choice {
                value: status.to_string(),
                label,
            })
            .collect();

        Self {
            title,
            subnav: redirections_subnav(&ctx),
            action,
            statuses,
            redirection,
            data,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("redirection_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }

    fn delete_url(&self, redirection: &RedirectionRecord) -> String {
        delete_url(&self.ctx, redirection.redirection_id)
    }
}

async fn load_redirection(state: &AppState, redirection_id: i64) -> Result<RedirectionRecord, WebError> {
    redirections::get_redirection(redirection_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

#[debug_handler]
pub async fn new(ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    Ok(FormTpl::new(ctx, None, RedirectionData::default(), FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<RedirectionForm>,
) -> Result<Response, WebError> {
    let data = RedirectionData::from(form);
    let mut conn = state.pool.acquire().await?;

    let redirection = match redirections::create_redirection(&data, admin.user_id, &mut conn).await {
        Ok(redirection) => redirection,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, None, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    session
        .insert("flash", format!("Die Weiterleitung für „{}“ wurde angelegt.", redirection.path))
        .await?;

    Ok(index_redirect(&ctx))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(redirection_id): Path<i64>,
) -> Result<Response, WebError> {
    let redirection = load_redirection(&state, redirection_id).await?;
    let data = RedirectionData::from_record(&redirection);

    Ok(FormTpl::new(ctx, Some(redirection), data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(redirection_id): Path<i64>,
    Form(form): Form<RedirectionForm>,
) -> Result<Response, WebError> {
    let redirection = load_redirection(&state, redirection_id).await?;
    let data = RedirectionData::from(form);
    let mut conn = state.pool.acquire().await?;

    let updated =
        match redirections::update_redirection(redirection.redirection_id, &data, admin.user_id, &mut conn).await {
            Ok(Some(updated)) => updated,
            Ok(None) => return Err(WebError::NotFound),

            Err(CoreError::Validation(errors)) => {
                let page = FormTpl::new(ctx, Some(redirection), data, errors);
                return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
            }

            Err(err) => return Err(err.into()),
        };

    session
        .insert("flash", format!("Die Weiterleitung für „{}“ wurde gespeichert.", updated.path))
        .await?;

    Ok(index_redirect(&ctx))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/redirections/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    redirection: RedirectionRecord,
}

impl DeleteTpl {
    fn delete_url(&self) -> String {
        delete_url(&self.ctx, self.redirection.redirection_id)
    }

    fn edit_url(&self) -> String {
        edit_url(&self.ctx, self.redirection.redirection_id)
    }
}

async fn confirm_page(state: &AppState, ctx: Ctx, redirection_id: i64) -> Result<Response, WebError> {
    let redirection = load_redirection(state, redirection_id).await?;

    Ok(DeleteTpl {
        title: format!("Weiterleitung „{}“ löschen", redirection.path),
        subnav: redirections_subnav(&ctx),
        redirection,
        ctx,
    }
    .into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(redirection_id): Path<i64>,
    Form(input): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    if !input.confirmed() {
        return confirm_page(&state, ctx, redirection_id).await;
    }

    let mut conn = state.pool.acquire().await?;

    let Some(redirection) = redirections::delete_redirection(redirection_id, admin.user_id, &mut conn).await? else {
        return Err(WebError::NotFound);
    };

    session
        .insert("flash", format!("Die Weiterleitung für „{}“ wurde gelöscht.", redirection.path))
        .await?;

    Ok(index_redirect(&ctx))
}
