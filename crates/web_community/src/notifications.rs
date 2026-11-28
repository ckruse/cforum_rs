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
use cf_domains::effects::Effects;
use cf_domains::notifications::{self, Column, Notification};
use cf_domains::{AppState, paths as domain_paths, threads};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::view_options::ViewOptions;
use crate::views::notifications as views;
use crate::views::subnav::Subnav;
use crate::views::users::SortHeader;
use crate::{paths, return_url};

#[derive(Debug, Default, Deserialize)]
pub struct ListParams {
    #[serde(default)]
    sort: Column,
    #[serde(default)]
    dir: String,
}

impl ListParams {
    fn descending(&self) -> bool {
        self.dir != "asc"
    }

    fn dir(&self) -> &'static str {
        if self.descending() { "desc" } else { "asc" }
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "notifications/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    notifications: Vec<Notification>,
    headers: Vec<SortHeader>,
    page_links: Vec<PageLink>,
    page: i64,
    sort: &'static str,
    dir: &'static str,
    subnav: Subnav,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    CurrentUser(user): CurrentUser,
    Query(params): Query<ListParams>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let per_page = ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT).max(1);
    let descending = params.descending();

    let mut conn = state.pool.acquire().await?;

    let listed = notifications::list_notifications(user.user_id, params.sort, descending, page, per_page, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let page_links = helpers::pagination(
        page,
        listed.pages,
        &domain_paths::notifications_url(&ctx.config),
        &ctx.url_flags,
        &[("sort", Some(params.sort.as_str())), ("dir", Some(params.dir()))],
    );

    Ok(IndexTpl {
        title: "Benachrichtigungen",
        notifications: listed.notifications,
        headers: views::sort_headers(&ctx, params.sort, descending),
        page_links,
        page,
        sort: params.sort.as_str(),
        dir: params.dir(),
        subnav: Subnav::default_for(&ctx),
        ctx,
    })
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path(notification_id): Path<i64>,
) -> Result<Response, WebError> {
    let notification = notifications::get_notification(user.user_id, notification_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let ids = [notification.notification_id];

    if ctx.settings.delete_read_notifications == Some(true) {
        notifications::delete(user.user_id, Some(&ids), &state.pool).await?;
    } else {
        notifications::mark_read(user.user_id, Some(&ids), true, &state.pool).await?;
    }

    Effects::new().counts_changed(user.user_id).apply(&state).await;

    if return_url::is_own(&ctx.config, &state.forums(), &notification.path) || is_local_path(&notification.path) {
        return Ok(Redirect::to(&notification.path).into_response());
    }

    Ok(Redirect::to(&paths::notifications_url(&ctx)).into_response())
}

#[derive(Debug, Default, Deserialize)]
pub struct ListState {
    #[serde(default)]
    p: Option<i64>,
    #[serde(flatten)]
    list: ListParams,
}

#[debug_handler]
pub async fn unread(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path(notification_id): Path<i64>,
    Form(data): Form<ListState>,
) -> Result<Response, WebError> {
    if notifications::mark_read(user.user_id, Some(&[notification_id]), false, &state.pool).await? == 0 {
        return Err(WebError::NotFound);
    }

    Effects::new().counts_changed(user.user_id).apply(&state).await;

    session
        .insert("flash", "Benachrichtigung erfolgreich als ungelesen markiert.")
        .await?;

    Ok(back_to_list(&ctx, data.p, &data.list))
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path(notification_id): Path<i64>,
    Form(data): Form<ListState>,
) -> Result<Response, WebError> {
    if notifications::delete(user.user_id, Some(&[notification_id]), &state.pool).await? == 0 {
        return Err(WebError::NotFound);
    }

    Effects::new().counts_changed(user.user_id).apply(&state).await;

    session
        .insert("flash", "Benachrichtigung erfolgreich gelöscht.")
        .await?;

    Ok(back_to_list(&ctx, data.p, &data.list))
}

#[derive(Debug, Deserialize)]
pub struct BatchData {
    batch: String,
    #[serde(default)]
    notifications: Vec<i64>,
    #[serde(default)]
    confirmed: Option<String>,
    #[serde(default)]
    p: Option<i64>,
    #[serde(flatten)]
    list: ListParams,
}

#[derive(Template, WebTemplate)]
#[template(path = "notifications/confirm_delete_all.html.j2")]
struct ConfirmDeleteAllTpl {
    ctx: Ctx,
    title: &'static str,
    count: i64,
    page: i64,
    sort: &'static str,
    dir: &'static str,
    cancel_url: String,
}

#[debug_handler]
pub async fn batch(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Form(data): Form<BatchData>,
) -> Result<Response, WebError> {
    if data.batch == "none" {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    let (action, scope) = data.batch.split_once(':').ok_or(WebError::NotFound)?;

    let ids = match scope {
        "all" => None,
        "selected" => Some(data.notifications.as_slice()),
        _ => return Err(WebError::NotFound),
    };

    if ids.is_some_and(|ids| ids.is_empty()) {
        session
            .insert("flash", "Es wurden keine Benachrichtigungen ausgewählt.")
            .await?;
        return Ok(back_to_list(&ctx, data.p, &data.list));
    }

    let message = match action {
        "mark_read" => {
            notifications::mark_read(user.user_id, ids, true, &state.pool).await?;
            "Die Benachrichtigungen wurden erfolgreich als gelesen markiert."
        }
        "mark_unread" => {
            notifications::mark_read(user.user_id, ids, false, &state.pool).await?;
            "Die Benachrichtigungen wurden erfolgreich als ungelesen markiert."
        }
        "delete" => {
            if ids.is_none() && data.confirmed.as_deref() != Some("1") {
                return confirm_delete_all(&state, ctx, user.user_id, data.p, &data.list).await;
            }

            notifications::delete(user.user_id, ids, &state.pool).await?;
            "Die Benachrichtigungen wurden erfolgreich gelöscht."
        }
        _ => return Err(WebError::NotFound),
    };

    Effects::new().counts_changed(user.user_id).apply(&state).await;
    session.insert("flash", message).await?;

    Ok(back_to_list(&ctx, data.p, &data.list))
}

async fn confirm_delete_all(
    state: &AppState,
    ctx: Ctx,
    user_id: i64,
    page: Option<i64>,
    list: &ListParams,
) -> Result<Response, WebError> {
    let counts = notifications::count_notifications(user_id, &state.pool).await?;

    Ok(ConfirmDeleteAllTpl {
        title: "Alle Benachrichtigungen löschen?",
        count: counts.read + counts.unread,
        page: page.unwrap_or(1),
        sort: list.sort.as_str(),
        dir: list.dir(),
        cancel_url: list_url(&ctx, page, list),
        ctx,
    }
    .into_response())
}

fn back_to_list(ctx: &Ctx, page: Option<i64>, list: &ListParams) -> Response {
    Redirect::to(&list_url(ctx, page, list)).into_response()
}

fn list_url(ctx: &Ctx, page: Option<i64>, list: &ListParams) -> String {
    helpers::page_url(
        &domain_paths::notifications_url(&ctx.config),
        &ctx.url_flags,
        &[("sort", Some(list.sort.as_str())), ("dir", Some(list.dir()))],
        page.unwrap_or(1),
    )
}

fn is_local_path(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && !path.chars().any(|c| c.is_control() || c == '\\')
}
