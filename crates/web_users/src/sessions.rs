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

use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::effects::Effects;
use cf_domains::live::Affected;
use cf_domains::{AppState, accounts, rate_limit};
use cf_web_base::form::{Form, FormRejection};
use cf_web_base::return_url::{self, ReturnTo};
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::{self, WebError};
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::middlewares::remember_me::{VALID_DAYS, build_cookie};
use crate::{paths, robots, spam};

#[derive(Debug, Deserialize)]
pub struct LoginData {
    #[serde(deserialize_with = "detrim::string")]
    login: String,
    password: String,
    #[serde(default)]
    remember_me: bool,
    #[serde(default)]
    return_to: Option<String>,
}

#[derive(Template, WebTemplate)]
#[template(path = "sessions/new.html.j2")]
struct New<'a> {
    ctx: Ctx,
    title: &'a str,
    data: &'a LoginData,
    unconfirmed: bool,
    error: Option<String>,
    email: Option<String>,
}

fn return_target(state: &AppState, ctx: &Ctx, return_to: Option<&str>) -> String {
    match return_to {
        Some(url) if return_url::is_own(&ctx.config, &state.forums(), url) => url.to_owned(),
        _ => paths::root_url(ctx),
    }
}

#[debug_handler]
pub async fn new(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Query(params): Query<ReturnTo>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        let target = return_target(&state, &ctx, params.return_to.as_deref());
        return Ok(Redirect::temporary(&target).into_response());
    }

    Ok((
        robots::NOINDEX,
        New {
            ctx,
            title: "Anmelden",
            data: &LoginData {
                login: String::new(),
                password: String::new(),
                remember_me: false,
                return_to: params.return_to,
            },
            unconfirmed: false,
            error: None,
            email: None,
        },
    )
        .into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ctx: Ctx,
    ClientIp(ip): ClientIp,
    Form(data): Form<LoginData>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        let target = return_target(&state, &ctx, data.return_to.as_deref());
        return Ok(Redirect::to(&target).into_response());
    }

    let user = accounts::find_user_for_login(&data.login, &state.pool).await?;

    let account_key = match &user {
        Some(user) => format!("user:{}", user.user_id),
        None => format!("login:{}", data.login.to_lowercase()),
    };

    let ip_attempt_key = format!("{account_key}:{}", rate_limit::ip_key(ip));

    let ip_hit = state.limits.login_failures.hit(&ip_attempt_key).await;
    let account_hit = state.limits.login_account_failures.hit(&account_key).await;

    let blocked = match (ip_hit, account_hit) {
        (Ok(()), Ok(())) => None,
        (Err(a), Err(b)) => Some(a.max(b)),
        (Err(retry_after), Ok(())) | (Ok(()), Err(retry_after)) => Some(retry_after),
    };

    if let Some(retry_after) = blocked {
        tracing::info!("login attempt limit exceeded");

        let retry_after_header = [(header::RETRY_AFTER, error::retry_after(retry_after).to_string())];

        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            retry_after_header,
            New {
                ctx,
                title: "Anmelden",
                data: &data,
                unconfirmed: false,
                error: Some(too_many_failures_message(retry_after)),
                email: None,
            },
        )
            .into_response());
    }

    let (error, unconfirmed, email) = match accounts::authenticate_loaded_user(user, &data.password, &state.pool).await
    {
        Ok(user) if user.is_confirmed() => {
            state.limits.login_failures.reset(&ip_attempt_key).await;
            state.limits.login_account_failures.reset(&account_key).await;

            session.insert("user_id", user.user_id).await?;
            session.insert("session_version", user.session_version).await?;

            session.cycle_id().await?;

            if data.remember_me {
                let expires = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * VALID_DAYS);
                let token = accounts::create_auth_token(user.user_id, expires, &state.pool).await?;
                let c = build_cookie(token, &ctx.config, VALID_DAYS);
                cookies.signed(&ctx.config.cookie_key).add(c);
            }

            let target = return_target(&state, &ctx, data.return_to.as_deref());
            return Ok(Redirect::to(&target).into_response());
        }

        Ok(user) => {
            // authenticated successfully, so this is no failed attempt
            state.limits.login_failures.reset(&ip_attempt_key).await;
            state.limits.login_account_failures.reset(&account_key).await;
            spam::RESEND_CONFIRMATION.start(&cookies, &ctx.config);
            ("Ihr Benutzer wurde noch nicht bestätigt".to_owned(), true, user.email)
        }

        Err(e) => (e.to_string(), false, None),
    };

    Ok((
        StatusCode::UNAUTHORIZED,
        New {
            ctx,
            title: "Anmelden",
            data: &data,
            unconfirmed,
            error: Some(error),
            email,
        },
    )
        .into_response())
}

fn too_many_failures_message(retry_after: Duration) -> String {
    let minutes = retry_after.as_secs().div_ceil(60).max(1);
    let unit = if minutes == 1 { "Minute" } else { "Minuten" };

    format!("Zu viele fehlgeschlagene Anmeldeversuche. Bitte versuchen Sie es in {minutes} {unit} erneut.")
}

#[derive(Debug, Deserialize)]
pub struct LogoutData {
    #[serde(default)]
    push_endpoint: Option<String>,
}

pub async fn logout(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ctx: Ctx,
    form: Result<Form<LogoutData>, FormRejection>,
) -> Result<Response, WebError> {
    let push_endpoint = form
        .ok()
        .and_then(|Form(data)| data.push_endpoint)
        .filter(|endpoint| !endpoint.is_empty());

    if let Some(user_id) = ctx.user_id()
        && let Err(e) = crate::push::deactivate_devices(&state, &session, user_id, push_endpoint.as_deref()).await
    {
        tracing::error!(e = ?e, "error removing push subscriptions of session");
    }

    session.flush().await?;

    if let Some(user_id) = ctx.user_id() {
        Effects::new()
            .access_changed(Affected::Users(vec![user_id]))
            .apply(&state)
            .await;
    }

    let signed = cookies.signed(&ctx.config.cookie_key);
    let cookie = signed.get("remember_me");
    let c = build_cookie(String::new(), &ctx.config, 0);

    signed.remove(c);

    let target = match &ctx.current_forum {
        Some(forum) if ctx.is_blog => paths::blog_url(&ctx, forum),
        _ => paths::root_url(&ctx),
    };

    let Some(cookie) = cookie else {
        return Ok(Redirect::to(&target).into_response());
    };

    let token = cookie.value();

    if let Err(e) = accounts::reset_auth_token(token, &state.pool).await {
        tracing::error!(e = ?e, "error resetting auth tokens");
    }

    Ok(Redirect::to(&target).into_response())
}
