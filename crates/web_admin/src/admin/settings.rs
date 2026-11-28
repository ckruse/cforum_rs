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
use cf_domains::forums::Forum;
use cf_domains::settings::{self, AdminInput, EmptyMode, Options};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use tower_sessions::Session;

use super::forums::{in_deletion_redirect, load_forum};
use crate::error::WebError;
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::AdminSubnav;
use crate::views::admin::settings::{AddGroup, FormState, Scope, SectionView, addable, sections};

const GLOBAL_INTRO: &str = "Diese Einstellungen gelten für alle Foren, solange ein Forum sie nicht selbst festlegt. \
                            Ein leeres Feld verwendet den angegebenen Standardwert.";
const FORUM_INTRO: &str =
    "Hier stehen nur die Einstellungen, die dieses Forum abweichend von den globalen Einstellungen festlegt.";

#[derive(Template, WebTemplate)]
#[template(path = "admin/settings/edit.html.j2")]
struct EditTpl {
    ctx: Ctx,
    title: String,
    intro: &'static str,
    subnav: AdminSubnav,
    action: String,
    cancel: String,
    forum: Option<Forum>,
    sections: Vec<SectionView>,
    addable: Vec<AddGroup>,
    errors: FieldErrors,
}

impl EditTpl {
    fn new(ctx: Ctx, forum: Option<Forum>, state: &FormState, fallback: &Options, errors: FieldErrors) -> Self {
        let config = &ctx.config;

        let (title, intro, action, cancel) = match &forum {
            Some(forum) => (
                format!("Einstellungen für „{}“", forum.name),
                FORUM_INTRO,
                domain_paths::admin_forum_settings_url(config, forum.forum_id),
                domain_paths::admin_forums_url(config),
            ),
            None => (
                "Globale Einstellungen".to_owned(),
                GLOBAL_INTRO,
                domain_paths::admin_settings_url(config),
                domain_paths::admin_url(config),
            ),
        };

        Self {
            subnav: AdminSubnav::new(&ctx),
            sections: sections(state, fallback),
            addable: addable(state, fallback),
            title,
            intro,
            action,
            cancel,
            forum,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("setting_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        self.sections
            .iter()
            .flat_map(|section| section.fields.iter())
            .filter(|field| !self.errors.get(field.key).is_empty())
            .map(|field| (field.key, field.label))
            .collect()
    }
}

struct Submission {
    input: AdminInput,
    add: Option<String>,
}

impl Submission {
    fn from_form(form: Vec<(String, String)>) -> Self {
        let adding = form.iter().any(|(key, _)| key == "add");

        let add = form
            .iter()
            .find(|(key, _)| key == "new_key")
            .map(|(_, value)| value.clone())
            .filter(|_| adding);

        Self {
            input: AdminInput::from_form(form),
            add,
        }
    }
}

async fn save(
    state: &AppState,
    forum_id: Option<i64>,
    input: &AdminInput,
    fallback: &Options,
    actor_id: i64,
) -> Result<Result<(), FieldErrors>, WebError> {
    let keys = settings::admin_keys(forum_id.is_some());

    let mode = match forum_id {
        Some(_) => EmptyMode::Explicit,
        None => EmptyMode::Remove,
    };

    let parsed = match settings::parse_admin_options(input, &keys, fallback, mode) {
        Ok(parsed) => parsed,
        Err(CoreError::Validation(errors)) => return Ok(Err(errors)),
        Err(err) => return Err(err.into()),
    };

    let mut conn = state.pool.acquire().await?;
    settings::save_admin_options(forum_id, &parsed, actor_id, &mut conn).await?;

    state.reload_settings().await?;

    Ok(Ok(()))
}

#[debug_handler]
pub async fn edit(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    let stored = settings::load_global_settings(&state.pool).await?;
    let form = FormState::stored(Scope::Global, stored.as_ref().map(|stored| &stored.options.0));

    Ok(EditTpl::new(ctx, None, &form, &Options::default(), FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<Vec<(String, String)>>,
) -> Result<Response, WebError> {
    let input = AdminInput::from_form(form);
    let fallback = Options::default();

    if let Err(errors) = save(&state, None, &input, &fallback, admin.user_id).await? {
        let page = EditTpl::new(ctx, None, &FormState::submitted(Scope::Global, input), &fallback, errors);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
    }

    session.insert("flash", "Die Einstellungen wurden gespeichert.").await?;

    Ok(Redirect::to(&domain_paths::admin_settings_url(&ctx.config)).into_response())
}

#[debug_handler]
pub async fn edit_forum(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    session: Session,
    Path(forum_id): Path<i64>,
) -> Result<Response, WebError> {
    let forum = load_forum(&state, forum_id).await?;

    if forum.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    let stored = settings::load_forum_settings(forum.forum_id, &state.pool).await?;
    let form = FormState::stored(Scope::Forum, stored.as_ref().map(|stored| &stored.options.0));
    let fallback = state.settings(None);

    Ok(EditTpl::new(ctx, Some(forum), &form, &fallback, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update_forum(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(forum_id): Path<i64>,
    Form(form): Form<Vec<(String, String)>>,
) -> Result<Response, WebError> {
    let forum = load_forum(&state, forum_id).await?;

    if forum.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    let Submission { input, add } = Submission::from_form(form);
    let fallback = state.settings(None);

    if let Some(key) = add {
        let mut form = FormState::submitted(Scope::Forum, input);
        form.add(&key);

        return Ok(EditTpl::new(ctx, Some(forum), &form, &fallback, FieldErrors::new()).into_response());
    }

    if let Err(errors) = save(&state, Some(forum.forum_id), &input, &fallback, admin.user_id).await? {
        let page = EditTpl::new(ctx, Some(forum), &FormState::submitted(Scope::Forum, input), &fallback, errors);
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
    }

    session
        .insert("flash", format!("Die Einstellungen für „{}“ wurden gespeichert.", forum.name))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_forum_settings_url(&ctx.config, forum.forum_id)).into_response())
}
