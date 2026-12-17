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
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{self, User};
use cf_domains::auditing::Act;
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use super::editable_user;
use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::middlewares::remember_me::build_cookie;
use crate::paths;

#[derive(Template, WebTemplate)]
#[template(path = "users/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    user: User,
    own: bool,
    errors: FieldErrors,
}

impl DeleteTpl {
    fn new(ctx: Ctx, user: User, own: bool, errors: FieldErrors) -> Self {
        Self {
            ctx: ctx.without_own_assets(),
            title: format!("Benutzerkonto „{}“ löschen", user.username),
            user,
            own,
            errors,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("user_{name}")
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "users/deletion_started.html.j2")]
struct StartedTpl {
    ctx: Ctx,
    title: &'static str,
}

#[derive(Deserialize)]
pub struct DeleteData {
    #[serde(default)]
    password: String,
}

#[debug_handler]
pub async fn confirm(State(state): State<AppState>, ctx: Ctx, Path(user_id): Path<i64>) -> Result<Response, WebError> {
    let (user, own) = editable_user(&state, &ctx, user_id).await?;

    Ok(DeleteTpl::new(ctx, user, own, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ctx: Ctx,
    Path(user_id): Path<i64>,
    Form(data): Form<DeleteData>,
) -> Result<Response, WebError> {
    let (user, own) = editable_user(&state, &ctx, user_id).await?;

    if own {
        match accounts::authenticate_loaded_user(Some(user.clone()), &data.password, &state.pool).await {
            Ok(_) => {}
            Err(CoreError::AuthenticationFailed) => {
                let mut errors = FieldErrors::new();
                errors.add("password", "Das Passwort ist falsch!");
                return Ok(rejected(ctx, user, own, errors));
            }
            Err(e) => return Err(e.into()),
        }
    }

    if user.protected {
        let mut errors = FieldErrors::new();
        errors.add("base", "Dieses Benutzerkonto ist vor Löschung geschützt.");
        return Ok(rejected(ctx, user, own, errors));
    }

    if accounts::is_last_admin(user.user_id, &state.pool).await? {
        let mut errors = FieldErrors::new();
        errors.add("base", "Der letzte aktive Administrator kann nicht gelöscht werden.");
        return Ok(rejected(ctx, user, own, errors));
    }

    let actor_id = ctx.user_id();
    let mut conn = state.pool.acquire().await?;
    accounts::delete_user(user.user_id, Act::Destroy, actor_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    if own {
        session.flush().await?;
        cookies
            .signed(&ctx.config.cookie_key)
            .remove(build_cookie(String::new(), &ctx.config, 0));

        return Ok(Redirect::to(&paths::deletion_started_url(&ctx)).into_response());
    }

    session
        .insert("flash", format!("Das Benutzerkonto „{}“ wird gelöscht.", user.username))
        .await?;

    Ok(Redirect::to(&domain_paths::users_url(&ctx.config)).into_response())
}

#[debug_handler]
pub async fn started(ctx: Ctx) -> impl IntoResponse {
    StartedTpl {
        ctx,
        title: "Benutzerkonto wird gelöscht",
    }
}

fn rejected(ctx: Ctx, user: User, own: bool, errors: FieldErrors) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, DeleteTpl::new(ctx, user, own, errors)).into_response()
}
