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
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::{AppState, accounts};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::middlewares::remember_me::{VALID_DAYS, build_cookie};
use crate::spam::{self, FormCheck};
use crate::{paths, robots};

#[derive(Template, WebTemplate)]
#[template(path = "passwords/new.html.j2")]
struct New {
    ctx: Ctx,
    title: &'static str,
}

#[debug_handler]
pub async fn new(ctx: Ctx, cookies: Cookies) -> Response {
    if ctx.current_user.is_some() {
        return Redirect::to(&paths::root_url(&ctx)).into_response();
    }

    spam::PASSWORD_RESET.start(&cookies, &ctx.config);

    (
        robots::NOINDEX,
        New {
            ctx,
            title: "Passwort zurücksetzen",
        },
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct ResetData {
    login: String,
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    Form(data): Form<ResetData>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    let form_check = spam::PASSWORD_RESET.check(&cookies, &ctx.config);

    if form_check == FormCheck::Expired {
        return spam::PASSWORD_RESET.expired(&session, &ctx.config).await;
    }

    session
        .insert("flash", "Sofern der Account existiert, wurde die E-Mail verschickt!")
        .await?;

    if let FormCheck::Rejected(reason) = form_check {
        spam::PASSWORD_RESET.log_rejection(reason, ip);
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    let mut conn = state.pool.acquire().await?;

    let Some(user) = accounts::find_user_for_login(&data.login, &mut *conn).await? else {
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    };

    accounts::request_password_reset(user.user_id, &mut conn).await?;

    Ok(Redirect::to(&paths::root_url(&ctx)).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "passwords/edit.html.j2")]
struct Edit {
    ctx: Ctx,
    title: &'static str,
    token: String,
    errors: FieldErrors,
}

impl Edit {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

#[derive(Debug, Deserialize)]
pub struct ConfirmData {
    token: String,
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Query(data): Query<ConfirmData>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    let Some(_user) = accounts::get_user_by_reset_password_token(&data.token, &state.pool).await? else {
        session
            .insert("flash", "Das Reset-Token ist ungültig oder der User ist inaktiv!")
            .await?;
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    };

    Ok((
        robots::NOINDEX,
        Edit {
            ctx,
            title: "Passwort ändern",
            token: data.token,
            errors: FieldErrors::new(),
        },
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
pub struct PasswordData {
    token: String,
    password: String,
    password_confirmation: String,
}

impl From<PasswordData> for accounts::PasswordReset {
    fn from(value: PasswordData) -> Self {
        Self {
            token: value.token,
            password: value.password,
            password_confirmation: value.password_confirmation,
        }
    }
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Form(data): Form<PasswordData>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    let mut conn = state.pool.acquire().await?;

    if accounts::get_user_by_reset_password_token(&data.token, &mut *conn)
        .await?
        .is_none()
    {
        session.insert("flash", "Das Reset-Token ist ungültig!").await?;
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    let data: accounts::PasswordReset = data.into();

    match accounts::reset_password(&data, &mut conn).await {
        Ok(Some(effects)) => {
            effects.apply(&state).await;

            session
                .insert("flash", "Das Passwort wurde erfolgreich zurück gesetzt!")
                .await?;
        }

        Ok(None) => {
            session.insert("flash", "Das Reset-Token ist ungültig!").await?;
        }

        Err(CoreError::Validation(errors)) => {
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                Edit {
                    ctx,
                    title: "Passwort ändern",
                    token: data.token,
                    errors,
                },
            )
                .into_response());
        }

        Err(e) => return Err(e.into()),
    };

    Ok(Redirect::to(&paths::root_url(&ctx)).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "passwords/change.html.j2")]
struct Change {
    ctx: Ctx,
    title: &'static str,
    errors: FieldErrors,
}

impl Change {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

#[debug_handler]
pub async fn show_change(session: Session, ctx: Ctx) -> Result<Response, WebError> {
    if ctx.current_user.is_none() {
        session
            .insert("flash", "Sie müssen eingeloggt sein, um dieses Feature zu nutzen!")
            .await?;

        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    Ok(Change {
        ctx,
        title: "Passwort ändern",
        errors: FieldErrors::new(),
    }
    .into_response())
}

#[derive(Deserialize)]
pub struct ChangeData {
    old_password: String,
    password: String,
    password_confirmation: String,
}

impl From<ChangeData> for accounts::PasswordChange {
    fn from(value: ChangeData) -> Self {
        Self {
            old_password: value.old_password,
            password: value.password,
            password_confirmation: value.password_confirmation,
        }
    }
}

#[debug_handler]
pub async fn change(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ctx: Ctx,
    Form(data): Form<ChangeData>,
) -> Result<Response, WebError> {
    let Some(user_id) = ctx.current_user.as_ref().map(|user| user.user_id) else {
        session
            .insert("flash", "Sie müssen eingeloggt sein, um dieses Feature zu nutzen!")
            .await?;

        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    };

    let data: accounts::PasswordChange = data.into();

    match accounts::change_password(user_id, &data, &state.pool).await {
        Ok(Some((session_version, effects))) => {
            effects.apply(&state).await;

            session.insert("session_version", session_version).await?;
            session.cycle_id().await?;

            let signed = cookies.signed(&ctx.config.cookie_key);
            if signed.get("remember_me").is_some() {
                let expires = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * VALID_DAYS);

                match accounts::create_auth_token(user_id, expires, &state.pool).await {
                    Ok(token) => {
                        signed.add(build_cookie(token, &ctx.config, VALID_DAYS));
                    }

                    Err(e) => {
                        tracing::error!(e = ?e, "error creating a new remember_me token");
                    }
                }
            }

            session
                .insert("flash", "Das Passwort wurde erfolgreich geändert!")
                .await?;

            Ok(Redirect::to(&paths::root_url(&ctx)).into_response())
        }

        Ok(None) => {
            session
                .insert("flash", "Das Passwort konnte nicht geändert werden!")
                .await?;

            Ok(Redirect::to(&paths::change_password_url(&ctx)).into_response())
        }

        Err(CoreError::Validation(errors)) => Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Change {
                ctx,
                title: "Passwort ändern",
                errors,
            },
        )
            .into_response()),

        Err(e) => Err(e.into()),
    }
}
