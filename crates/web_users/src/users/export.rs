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
use axum::body::Body;
use axum::debug_handler;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{self, User};
use cf_domains::exports::{self, Requested, UserExport};
use cf_domains::{AppState, profiles};
use cf_web_base::form::Form;
use jiff_sqlx::DateTime;
use serde::Deserialize;
use tokio_util::io::ReaderStream;
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::paths;

#[derive(Template, WebTemplate)]
#[template(path = "users/export.html.j2")]
struct ExportTpl {
    ctx: Ctx,
    title: &'static str,
    user: User,
    export: Option<UserExport>,
    errors: FieldErrors,
}

impl ExportTpl {
    fn new(ctx: Ctx, user: User, export: Option<UserExport>, errors: FieldErrors) -> Self {
        Self {
            ctx: ctx.without_own_assets(),
            title: "Daten exportieren",
            user,
            export,
            errors,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("user_{name}")
    }

    fn is_running(&self) -> bool {
        self.export.as_ref().is_some_and(UserExport::is_running)
    }

    fn ready_export(&self) -> Option<(&DateTime, &DateTime)> {
        let export = self.export.as_ref().filter(|export| export.ready_file().is_some())?;

        Some((export.finished_at.as_ref()?, export.expires_at.as_ref()?))
    }
}

#[derive(Deserialize)]
pub struct ExportData {
    #[serde(default)]
    password: String,
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, Path(user_id): Path<i64>) -> Result<Response, WebError> {
    let user = own_user(&state, &ctx, user_id).await?;
    let export = exports::get_export(user.user_id, &state.pool).await?;

    Ok(ExportTpl::new(ctx, user, export, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Path(user_id): Path<i64>,
    Form(data): Form<ExportData>,
) -> Result<Response, WebError> {
    let user = own_user(&state, &ctx, user_id).await?;

    match accounts::authenticate_loaded_user(Some(user.clone()), &data.password, &state.pool).await {
        Ok(_) => {}
        Err(CoreError::AuthenticationFailed) => {
            let mut errors = FieldErrors::new();
            errors.add("password", "Das Passwort ist falsch!");
            return rejected(&state, ctx, user, errors).await;
        }
        Err(e) => return Err(e.into()),
    }

    let mut conn = state.pool.acquire().await?;

    if exports::request_export(&state.config.export_dir, user.user_id, &mut conn).await? == Requested::AlreadyRunning {
        let mut errors = FieldErrors::new();
        errors.add("base", "Ihr Datenexport wird bereits erstellt.");
        return rejected(&state, ctx, user, errors).await;
    }

    session
        .insert("flash", "Ihr Datenexport wird erstellt. Sie erhalten eine E-Mail, sobald er zum Download bereitsteht.")
        .await?;

    Ok(Redirect::to(&paths::user_export_url(&ctx, user.user_id)).into_response())
}

#[debug_handler]
pub async fn download(State(state): State<AppState>, ctx: Ctx, Path(user_id): Path<i64>) -> Result<Response, WebError> {
    let user = own_user(&state, &ctx, user_id).await?;

    let export = exports::get_export(user.user_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let path = export
        .ready_file()
        .and_then(|file_name| exports::export_path(&state.config.export_dir, file_name))
        .ok_or(WebError::NotFound)?;

    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(WebError::NotFound),
        Err(error) => return Err(WebError::Internal(error.to_string())),
    };

    let length = file
        .metadata()
        .await
        .map_err(|error| WebError::Internal(error.to_string()))?
        .len();

    let date = export
        .finished_at
        .map(|at| at.to_jiff().date().to_string())
        .unwrap_or_default();
    let disposition = format!("attachment; filename=\"selfhtml-forum-export-{}-{date}.zip\"", user.user_id);

    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CONTENT_LENGTH, length.to_string()),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
        ],
        Body::from_stream(ReaderStream::new(file)),
    )
        .into_response())
}

async fn own_user(state: &AppState, ctx: &Ctx, user_id: i64) -> Result<User, WebError> {
    let own = ctx.current_user.as_ref().is_some_and(|u| u.user_id == user_id);

    if !own {
        return Err(WebError::Forbidden);
    }

    profiles::get_profile_user(user_id, &state.pool)
        .await?
        .filter(|user| !user.in_deletion)
        .ok_or(WebError::NotFound)
}

async fn rejected(state: &AppState, ctx: Ctx, user: User, errors: FieldErrors) -> Result<Response, WebError> {
    let export = exports::get_export(user.user_id, &state.pool).await?;

    Ok((StatusCode::UNPROCESSABLE_ENTITY, ExportTpl::new(ctx, user, export, errors)).into_response())
}
