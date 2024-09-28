use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::{AppState, accounts};
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::middlewares::remember_me::{VALID_DAYS, build_cookie};

#[derive(Default, Debug, Deserialize)]
pub struct LoginData {
    #[serde(deserialize_with = "detrim::string")]
    login: String,
    password: String,
    #[serde(default)]
    remember_me: bool,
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

#[debug_handler]
pub async fn new(session: Session, ctx: Ctx) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::temporary(&cf_paths::root_url(&ctx.config)).into_response());
    }

    Ok(New {
        ctx,
        title: "Anmelden",
        data: &LoginData::default(),
        unconfirmed: false,
        error: None,
        email: None,
    }
    .into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ctx: Ctx,
    Form(data): Form<LoginData>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    }

    let (error, unconfirmed, email) = match accounts::authenticate_user(&data.login, &data.password, &state.pool).await
    {
        Ok(user) if user.is_confirmed() => {
            session.insert("user_id", user.user_id).await?;
            session.insert("session_version", user.session_version).await?;

            session.cycle_id().await?;

            if data.remember_me {
                let expires = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * VALID_DAYS);
                let token = accounts::create_auth_token(user.user_id, expires, &state.pool).await?;
                let c = build_cookie(token, &ctx.config, VALID_DAYS);
                cookies.signed(&ctx.config.cookie_key).add(c);
            }

            return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
        }

        Ok(user) => ("Ihr Benutzer wurde noch nicht bestätigt".to_owned(), true, user.email),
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

pub async fn logout(
    State(state): State<AppState>,
    session: Session,
    cookies: Cookies,
    ctx: Ctx,
) -> Result<Response, WebError> {
    session.flush().await?;

    let signed = cookies.signed(&ctx.config.cookie_key);
    let cookie = signed.get("remember_me");
    let c = build_cookie(String::new(), &ctx.config, 0);

    signed.remove(c);

    let Some(cookie) = cookie else {
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    };

    let token = cookie.value();

    if let Err(e) = accounts::reset_auth_token(token, &state.pool).await {
        tracing::error!(e = ?e, "error resetting auth tokens");
    }

    Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response())
}
