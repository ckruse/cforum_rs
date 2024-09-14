use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::{AppState, accounts};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::jobs::users::ResetPasswordMailerJob;
use crate::middlewares::context::Ctx;

#[derive(Template, WebTemplate)]
#[template(path = "password_reset/new.html.j2")]
struct New {
    ctx: Ctx,
    title: &'static str,
}

#[debug_handler]
pub async fn new(ctx: Ctx) -> Response {
    if ctx.current_user.is_some() {
        return Redirect::to(&cf_paths::root_url(&ctx.config)).into_response();
    }

    New {
        ctx,
        title: "Passwort zurücksetzen",
    }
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
    Form(data): Form<ResetData>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    }

    session
        .insert("flash", "Sofern der Account existiert wurde die Email verschickt!")
        .await?;

    let mut conn = state.pool.acquire().await?;

    let Some(user) = accounts::find_user_for_login(&data.login, &mut *conn).await? else {
        // TODO: show form again?
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    };

    let Some(token) = accounts::create_password_reset_token(user.user_id, &mut *conn).await? else {
        // TODO: show form again?
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    };

    cf_jobs::enqueue(
        ResetPasswordMailerJob {
            user_id: user.user_id,
            token,
        },
        EnqueueOpts::default(),
        &mut conn,
    )
    .await?;

    Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "password_reset/edit.html.j2")]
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
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    }

    let Some(_user) = accounts::get_user_by_reset_password_token(&data.token, &state.pool).await? else {
        session
            .insert("flash", "Das Reset-Token ist ungültig oder der User ist inaktiv!")
            .await?;
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    };

    Ok(Edit {
        ctx,
        title: "Passwort ändern",
        token: data.token,
        errors: FieldErrors::new(),
    }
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
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    }

    let mut conn = state.pool.acquire().await?;

    let Some(user) = accounts::get_user_by_reset_password_token(&data.token, &mut *conn).await? else {
        session.insert("flash", "Das Reset-Token ist ungültig!").await?;
        return Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response());
    };

    let data: accounts::PasswordReset = data.into();

    match accounts::reset_password(&data, &mut conn).await {
        Ok(true) => {
            state.users.invalidate(&user.user_id).await;
            session
                .insert("flash", "Das Passwort wurde erfolgreich zurück gesetzt!")
                .await?;
        }

        Ok(false) => {
            session.insert("flash", "Das Reset-Token ist ungültig!").await?;
        }

        Err(CoreError::Validation(errors)) => {
            return Ok(Edit {
                ctx,
                title: "Passwort ändern",
                token: data.token,
                errors,
            }
            .into_response());
        }

        Err(e) => return Err(e.into()),
    };

    Ok(Redirect::to(&cf_paths::root_url(&ctx.config)).into_response())
}
