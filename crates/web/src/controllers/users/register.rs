use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{ResendUserConfirmationMailerJob, UserConfirmationMailerJob};
use cf_domains::{AppState, accounts};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::spam::{self, FormCheck};

#[derive(Template, WebTemplate)]
#[template(path = "registration/new.html.j2")]
struct New {
    ctx: Ctx,
    title: &'static str,
    username: String,
    email: String,
    errors: FieldErrors,
}

impl New {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

#[debug_handler]
pub async fn new(ctx: Ctx, session: Session, cookies: Cookies) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    spam::REGISTRATION.start(&cookies, &ctx.config);

    Ok(New {
        ctx,
        title: "Benutzer registrieren",
        username: String::new(),
        email: String::new(),
        errors: FieldErrors::new(),
    }
    .into_response())
}

#[derive(Debug, Deserialize)]
pub struct RegistrationData {
    #[serde(deserialize_with = "detrim::string")]
    pub username: String,
    #[serde(deserialize_with = "detrim::string")]
    pub email: String,
    pub password: String,
    pub password_confirmation: String,
    #[serde(default)]
    pub homepage: String,
}

impl From<RegistrationData> for accounts::RegistrationData {
    fn from(value: RegistrationData) -> Self {
        Self {
            username: value.username,
            email: value.email,
            password: value.password,
            password_confirmation: value.password_confirmation,
        }
    }
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    Form(data): Form<RegistrationData>,
) -> Result<Response, WebError> {
    if ctx.current_user.is_some() {
        session.insert("flash", "Sie sind bereits eingeloggt!").await?;
        return Ok(Redirect::to(&paths::root_url(&ctx)).into_response());
    }

    if !data.homepage.is_empty() {
        spam::REGISTRATION.log_rejection("honeypot", ip);
        return Ok(Redirect::to(&paths::registration_successful_url(&ctx)).into_response());
    }

    match spam::REGISTRATION.check(&cookies, &ctx.config) {
        FormCheck::Valid => {}
        FormCheck::Expired => return spam::REGISTRATION.expired(&session, &ctx.config).await,

        FormCheck::Rejected(reason) => {
            spam::REGISTRATION.log_rejection(reason, ip);
            return Ok(Redirect::to(&paths::registration_successful_url(&ctx)).into_response());
        }
    }

    let data: accounts::RegistrationData = data.into();
    let mut conn = state.pool.begin().await?;

    match accounts::create_user(&data, ctx.settings.nick_black_list.as_deref().unwrap_or_default(), &mut conn).await {
        Ok(accounts::Create::Created(user)) => {
            cf_jobs::enqueue(UserConfirmationMailerJob { user_id: user.user_id }, EnqueueOpts::default(), &mut conn)
                .await?;

            conn.commit().await?;

            Ok(Redirect::to(&paths::registration_successful_url(&ctx)).into_response())
        }

        Ok(accounts::Create::EmailTaken) => {
            cf_jobs::enqueue(
                ResendUserConfirmationMailerJob {
                    email: data.email,
                    rogue: true,
                },
                EnqueueOpts::default(),
                &mut conn,
            )
            .await?;

            conn.commit().await?;

            Ok(Redirect::to(&paths::registration_successful_url(&ctx)).into_response())
        }

        Err(CoreError::Validation(errors)) => Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            New {
                ctx,
                title: "Benutzer registrieren",
                username: data.username,
                email: data.email,
                errors,
            },
        )
            .into_response()),

        Err(e) => Err(e.into()),
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "registration/created.html.j2")]
struct Created {
    ctx: Ctx,
    title: &'static str,
}

#[debug_handler]
pub async fn created(ctx: Ctx) -> impl IntoResponse {
    Created {
        ctx,
        title: "Benutzerkonto erstellt",
    }
}

#[derive(Deserialize)]
pub struct ConfirmData {
    token: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "registration/confirm.html.j2")]
struct Confirm {
    ctx: Ctx,
    title: &'static str,
    token: String,
}

pub async fn show_confirm(ctx: Ctx, data: Query<ConfirmData>) -> impl IntoResponse {
    Confirm {
        ctx,
        title: "Benutzerkonto bestätigen",
        token: data.token.clone(),
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "registration/confirm_failed.html.j2")]
struct ConfirmFailed {
    ctx: Ctx,
    title: &'static str,
}

#[debug_handler]
pub async fn confirm(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    Form(data): Form<ConfirmData>,
) -> Result<Response, WebError> {
    let Some(_user) = accounts::confirm_user(&data.token, &state.pool).await? else {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            ConfirmFailed {
                ctx,
                title: "Bestätigung fehlgeschlagen",
            },
        )
            .into_response());
    };

    session
        .insert("flash", "Das Benutzerkonto wurde erfolgreich bestätigt, Sie können sich jetzt anmelden!")
        .await?;

    Ok(Redirect::to(&paths::root_url(&ctx)).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "registration/resend_confirmation.html.j2")]
struct Resend<'a> {
    ctx: Ctx,
    title: &'static str,
    email: &'a str,
}

#[debug_handler]
pub async fn new_resend(ctx: Ctx, cookies: Cookies) -> impl IntoResponse {
    spam::RESEND_CONFIRMATION.start(&cookies, &ctx.config);

    Resend {
        ctx,
        title: "Bestätigungsemail erneut versenden",
        email: "",
    }
}

#[derive(Deserialize, Debug)]
pub struct ResendData {
    #[serde(deserialize_with = "detrim::string")]
    email: String,
}

#[debug_handler]
pub async fn resend(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    Form(data): Form<ResendData>,
) -> Result<Response, WebError> {
    match spam::RESEND_CONFIRMATION.check(&cookies, &ctx.config) {
        FormCheck::Valid => {
            let mut conn = state.pool.acquire().await?;

            cf_jobs::enqueue(
                ResendUserConfirmationMailerJob {
                    email: data.email,
                    rogue: false,
                },
                EnqueueOpts::default(),
                &mut conn,
            )
            .await?;
        }

        FormCheck::Expired => return spam::RESEND_CONFIRMATION.expired(&session, &ctx.config).await,
        FormCheck::Rejected(reason) => spam::RESEND_CONFIRMATION.log_rejection(reason, ip),
    }

    session
        .insert("flash", "Falls ein Benutzerkonto mit dieser Email existiert, wurde die Bestätigungsemail verschickt!")
        .await?;

    Ok(Redirect::to(&paths::root_url(&ctx)).into_response())
}
