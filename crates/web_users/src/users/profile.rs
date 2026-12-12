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

use std::collections::HashMap;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{self, EmailConfirmation, ProfileData, ProfileUpdate, User};
use cf_domains::badges::BadgeType;
use cf_domains::{AppState, paths as domain_paths, profiles, settings};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use super::editable_user;
use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::push::PushSettings;
use crate::thread_queries::visibility;
use crate::views::users as views;
use crate::{helpers, paths, robots};

const PERSONAL_KEYS: [&str; 7] = [
    "email",
    "url",
    "norelnofollow",
    "jabber_id",
    "twitter_handle",
    "mastodon",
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
    push: Option<PushSettings>,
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

    fn email_help(&self) -> &'static str {
        "Wird nicht veröffentlicht. Eine neue Adresse muss über einen Link per Mail bestätigt werden. Ein neuer \
         Bestätigungslink kann höchstens alle 10 Minuten verschickt werden."
    }
}

async fn sections(state: &AppState, ctx: &Ctx, user: &User) -> Result<Sections, WebError> {
    let vis = visibility(ctx);
    let (messages, session_user) = tokio::try_join!(
        profiles::count_messages(user.user_id, &vis, None, &state.pool),
        accounts::get_session_user(user.user_id, &state.pool),
    )?;

    Ok(Sections {
        personal: messages > 0,
        seo: session_user.as_ref().is_some_and(|u| u.has_badge(BadgeType::SeoProfi)),
        moderator: session_user
            .as_ref()
            .is_some_and(|u| u.moderates_any_forum(&state.forums())),
    })
}

async fn push_settings(state: &AppState, user: &User, own: bool) -> Result<Option<PushSettings>, WebError> {
    if !own {
        return Ok(None);
    }

    crate::push::settings(state, user.user_id).await
}

fn edit_page(
    ctx: &Ctx,
    user: User,
    own: bool,
    sections: Sections,
    values: HashMap<String, String>,
    errors: FieldErrors,
    push: Option<PushSettings>,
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
        push,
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
    let push = push_settings(&state, &user, own).await?;

    Ok(edit_page(&ctx, user, own, sections, values, FieldErrors::new(), push).into_response())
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
        password: values.get("current_password").cloned().unwrap_or_default(),
        settings: values
            .iter()
            .filter(|(key, _)| sections.shows(key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    };

    let global = state.settings(None);
    let editor_id = ctx.user_id().ok_or(WebError::Forbidden)?;
    let mut conn = state.pool.acquire().await?;

    let (update, effects) = match accounts::update_profile(&user, &data, &global, editor_id, &mut conn).await {
        Ok(updated) => updated,

        Err(CoreError::Validation(errors)) => {
            let push = push_settings(&state, &user, own).await?;
            let page = edit_page(&ctx, user, own, sections, values, errors, push);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(e) => return Err(e.into()),
    };

    effects.apply(&state).await;

    match update {
        ProfileUpdate::Updated => {
            session.insert("flash", "Das Profil wurde gespeichert.").await?;
        }

        ProfileUpdate::EmailChanged { mail_at } => {
            let flash = match mail_at {
                Some(at) => format!(
                    "Das Profil wurde gespeichert. Die Mail mit dem Bestätigungslink für die neue E-Mail-Adresse wird \
                     ab {} Uhr verschickt.",
                    helpers::format_date(&at, Some("%H:%M"))
                ),

                None => "Das Profil wurde gespeichert. Die neue E-Mail-Adresse wird übernommen, sobald sie über den \
                         Link in der Mail bestätigt wurde."
                    .to_owned(),
            };

            session.insert("flash", flash).await?;
        }
    }

    Ok(Redirect::to(&paths::edit_user_url(&ctx, user.user_id)).into_response())
}

#[debug_handler]
pub async fn discard_email_change(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Path(user_id): Path<i64>,
) -> Result<Response, WebError> {
    let (user, _) = editable_user(&state, &ctx, user_id).await?;
    let editor_id = ctx.user_id().ok_or(WebError::Forbidden)?;
    let mut conn = state.pool.acquire().await?;

    accounts::discard_email_change(user.user_id, editor_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    session
        .insert("flash", "Die Änderung der E-Mail-Adresse wurde verworfen.")
        .await?;

    Ok(Redirect::to(&paths::edit_user_url(&ctx, user.user_id)).into_response())
}

#[derive(Debug, Deserialize)]
pub struct ConfirmParams {
    #[serde(default)]
    token: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "users/confirm_email.html.j2")]
struct ConfirmEmail {
    ctx: Ctx,
    title: &'static str,
    token: String,
}

#[debug_handler]
pub async fn show_confirm_email(ctx: Ctx, Query(params): Query<ConfirmParams>) -> impl IntoResponse {
    (
        robots::NOINDEX,
        ConfirmEmail {
            ctx,
            title: "E-Mail-Adresse bestätigen",
            token: params.token,
        },
    )
}

#[debug_handler]
pub async fn confirm_email(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    Form(params): Form<ConfirmParams>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;

    let (confirmation, effects) = accounts::confirm_email_change(&params.token, &mut conn).await?;
    effects.apply(&state).await;

    let flash = match confirmation {
        EmailConfirmation::Confirmed(_) => "Die neue E-Mail-Adresse wurde bestätigt.",

        EmailConfirmation::Taken => "Die E-Mail-Adresse wird bereits von einem anderen Benutzerkonto verwendet.",
        EmailConfirmation::Invalid => "Der Bestätigungslink ist ungültig oder abgelaufen.",
    };

    session.insert("flash", flash).await?;

    Ok(Redirect::to(&paths::root_url(&ctx)).into_response())
}
