use std::collections::HashMap;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{self, EmailConfirmation, ProfileData, ProfileUpdate, User};
use cf_domains::badges::BadgeType;
use cf_domains::effects::Effects;
use cf_domains::live::Affected;
use cf_domains::{AppState, paths as domain_paths, profiles, settings};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use tower_sessions::Session;

use super::editable_user;
use crate::error::WebError;
use crate::jobs::users::EmailChangeMailerJob;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::thread_queries::visibility;
use crate::views::users as views;

const PERSONAL_KEYS: [&str; 6] = [
    "email",
    "url",
    "norelnofollow",
    "jabber_id",
    "twitter_handle",
    "description",
];

struct Sections {
    personal: bool,
    seo: bool,
    moderator: bool,
}

impl Sections {
    fn shows(&self, key: &str) -> bool {
        match key {
            "norelnofollow" => self.personal && self.seo,
            "notify_on_flagged" => self.moderator,
            key if PERSONAL_KEYS.contains(&key) => self.personal,
            _ => true,
        }
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "users/edit.html.j2")]
struct EditTpl {
    ctx: Ctx,
    title: String,
    user: User,
    own: bool,
    avatar: Option<String>,
    sections: Sections,
    values: HashMap<String, String>,
    errors: FieldErrors,
}

impl EditTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("user_{name}")
    }

    fn value(&self, name: &str) -> String {
        self.values.get(name).cloned().unwrap_or_default()
    }

    fn shows(&self, name: &str) -> bool {
        self.sections.shows(name)
    }

    fn email_help(&self) -> String {
        let help = "Wird nicht veröffentlicht. Eine neue Adresse muss über einen Link per Mail bestätigt werden.";

        match &self.user.unconfirmed_email {
            Some(pending) => format!("{help} Die Adresse {pending} wartet noch auf ihre Bestätigung."),
            None => help.to_owned(),
        }
    }
}

async fn sections(state: &AppState, ctx: &Ctx, user: &User) -> Result<Sections, WebError> {
    let vis = visibility(ctx);
    let (messages, session_user, moderators) = tokio::try_join!(
        profiles::count_messages(user.user_id, &vis, &state.pool),
        accounts::get_session_user(user.user_id, &state.pool),
        accounts::list_moderators(&state.pool),
    )?;

    Ok(Sections {
        personal: messages > 0,
        seo: session_user.is_some_and(|u| u.has_badge(BadgeType::SeoProfi)),
        moderator: moderators.iter().any(|m| m.user_id == user.user_id),
    })
}

fn edit_page(
    ctx: &Ctx,
    user: User,
    own: bool,
    sections: Sections,
    values: HashMap<String, String>,
    errors: FieldErrors,
) -> EditTpl {
    EditTpl {
        title: format!("Profil und Einstellungen von „{}“ bearbeiten", user.username),
        avatar: domain_paths::medium_avatar_url(&ctx.config, Some(&user)),
        ctx: ctx.without_own_assets(),
        user,
        own,
        sections,
        values,
        errors,
    }
}

#[debug_handler]
pub async fn edit(State(state): State<AppState>, ctx: Ctx, Path(user_id): Path<i64>) -> Result<Response, WebError> {
    let (user, own) = editable_user(&state, &ctx, user_id).await?;
    let sections = sections(&state, &ctx, &user).await?;

    let global = state.settings(None);
    let options = match settings::load_user_settings(user.user_id, &state.pool).await? {
        Some(stored) => stored.options.0.user_settings().or(&global),
        None => global.as_ref().clone(),
    };
    let values = views::profile_values(&user, &options);

    Ok(edit_page(&ctx, user, own, sections, values, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Path(user_id): Path<i64>,
    Form(form): Form<Vec<(String, String)>>,
) -> Result<Response, WebError> {
    let (user, own) = editable_user(&state, &ctx, user_id).await?;
    let sections = sections(&state, &ctx, &user).await?;
    let values = views::submitted_values(form);

    let data = ProfileData {
        username: values.get("username").cloned().unwrap_or_default(),
        email: values.get("user_email").cloned().unwrap_or_default(),
        settings: values
            .iter()
            .filter(|(key, _)| sections.shows(key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    };

    let global = state.settings(None);
    let editor_id = ctx.user_id().ok_or(WebError::Forbidden)?;
    let mut conn = state.pool.begin().await?;

    let result = accounts::update_profile(&user, &data, &global, editor_id, &mut conn).await;

    match result {
        Ok(ProfileUpdate::Updated) => {
            conn.commit().await?;
            session.insert("flash", "Das Profil wurde gespeichert.").await?;
        }

        Ok(ProfileUpdate::EmailChanged) => {
            cf_jobs::enqueue(EmailChangeMailerJob { user_id: user.user_id }, EnqueueOpts::default(), &mut conn).await?;
            conn.commit().await?;

            session
                .insert(
                    "flash",
                    "Das Profil wurde gespeichert. Die neue Email-Adresse wird übernommen, sobald sie über den Link \
                     in der Mail bestätigt wurde.",
                )
                .await?;
        }

        Err(CoreError::Validation(errors)) => {
            let page = edit_page(&ctx, user, own, sections, values, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(e) => return Err(e.into()),
    }

    Effects::new()
        .access_changed(Affected::Users(vec![user.user_id]))
        .apply(&state)
        .await;

    Ok(Redirect::to(&paths::edit_user_url(&ctx, user.user_id)).into_response())
}

#[derive(Debug, Deserialize)]
pub struct ConfirmParams {
    #[serde(default)]
    token: String,
}

#[debug_handler]
pub async fn confirm_email(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Query(params): Query<ConfirmParams>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;

    let flash = match accounts::confirm_email_change(&params.token, &mut conn).await? {
        EmailConfirmation::Confirmed(user_id) => {
            Effects::new().user_changed(user_id).apply(&state).await;
            "Die neue Email-Adresse wurde bestätigt."
        }

        EmailConfirmation::Taken => "Die Email-Adresse wird bereits von einem anderen Benutzerkonto verwendet.",
        EmailConfirmation::Invalid => "Der Bestätigungslink ist ungültig oder abgelaufen.",
    };

    session.insert("flash", flash).await?;

    Ok(Redirect::to(&paths::root_url(&ctx)).into_response())
}
