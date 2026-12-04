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
use cf_domains::forums::{self, AdminListedForum, Forum, ForumData, ForumType};
use cf_domains::groups::AccessLevel;
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::{AdminSubnav, forum_type_label, permission_label};
use crate::{helpers, paths};

const ON: &str = "true";
const OFF: &str = "false";
const IN_DELETION: &str = "Dieses Forum wird gerade gelöscht.";

fn forums_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neues Forum", domain_paths::admin_new_forum_url(&ctx.config))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/forums/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    forums: Vec<AdminListedForum>,
}

impl IndexTpl {
    fn guest_permission(&self, forum: &AdminListedForum) -> &'static str {
        permission_label(forum.guest_access)
    }

    fn user_permission(&self, forum: &AdminListedForum) -> &'static str {
        permission_label(forum.user_access)
    }

    fn kind(&self, forum: &AdminListedForum) -> &'static str {
        forum_type_label(forum.r#type)
    }

    fn is_blog(&self, forum: &AdminListedForum) -> bool {
        forum.r#type == ForumType::Blog
    }

    fn view_url(&self, forum: &AdminListedForum) -> String {
        format!("{}{}", domain_paths::root_url(&self.ctx.config), forum.slug)
    }

    fn blog_url(&self, forum: &AdminListedForum) -> Option<String> {
        forum
            .host
            .as_deref()
            .map(|host| format!("{}/", self.ctx.config.origin_for_host(host)))
    }
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let forums = forums::list_admin_forums(&state.pool).await?;

    Ok(IndexTpl {
        title: "Foren verwalten",
        subnav: forums_subnav(&ctx),
        forums,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct ForumForm {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    short_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    keywords: String,
    #[serde(default)]
    guest_access: String,
    #[serde(default)]
    user_access: String,
    #[serde(default)]
    forum_type: String,
    #[serde(default)]
    host: String,
    #[serde(default)]
    position: String,
    #[serde(default)]
    active: Vec<String>,
    #[serde(default)]
    visible: Vec<String>,
}

fn checked(values: &[String]) -> bool {
    values.iter().any(|value| value == ON)
}

impl From<ForumForm> for ForumData {
    fn from(form: ForumForm) -> Self {
        Self {
            active: checked(&form.active),
            visible: checked(&form.visible),
            slug: form.slug,
            short_name: form.short_name,
            name: form.name,
            description: form.description,
            keywords: form.keywords,
            guest_access: form.guest_access,
            user_access: form.user_access,
            forum_type: form.forum_type,
            host: form.host,
            position: form.position,
        }
    }
}

const FIELDS: [(&str, &str); 10] = [
    ("name", "Name"),
    ("short_name", "Kurzname"),
    ("slug", "Slug"),
    ("description", "Beschreibung"),
    ("keywords", "Schlüsselwörter"),
    ("guest_access", "Rechte für Gäste"),
    ("user_access", "Rechte für angemeldete Benutzer"),
    ("forum_type", "Art"),
    ("host", "Host"),
    ("position", "Position"),
];

struct Choice {
    value: &'static str,
    label: &'static str,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/forums/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    forum: Option<Forum>,
    slug_locked: bool,
    action: String,
    data: ForumData,
    active: &'static str,
    visible: &'static str,
    permissions: Vec<Choice>,
    kinds: Vec<Choice>,
    errors: FieldErrors,
}

impl FormTpl {
    fn new(ctx: Ctx, forum: Option<Forum>, slug_locked: bool, data: ForumData, errors: FieldErrors) -> Self {
        let (title, action) = match &forum {
            Some(forum) => (
                format!("Forum „{}“ bearbeiten", forum.name),
                domain_paths::admin_edit_forum_url(&ctx.config, forum.forum_id),
            ),
            None => ("Neues Forum".to_owned(), domain_paths::admin_forums_url(&ctx.config)),
        };

        let permissions = AccessLevel::FORUM
            .into_iter()
            .map(|permission| Choice {
                value: permission.as_str(),
                label: permission_label(permission),
            })
            .collect();

        let kinds = ForumType::ALL
            .into_iter()
            .map(|kind| Choice {
                value: kind.as_str(),
                label: forum_type_label(kind),
            })
            .collect();

        Self {
            title,
            subnav: forums_subnav(&ctx),
            action,
            slug_locked,
            active: if data.active { ON } else { OFF },
            visible: if data.visible { ON } else { OFF },
            permissions,
            kinds,
            forum,
            data,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("forum_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }
}

pub(super) async fn load_forum(state: &AppState, forum_id: i64) -> Result<Forum, WebError> {
    forums::get_admin_forum(forum_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

async fn has_threads(state: &AppState, forum_id: i64) -> Result<bool, WebError> {
    let (threads, _) = forums::forum_counts(forum_id, &state.pool).await?;

    Ok(threads > 0)
}

pub(super) async fn in_deletion_redirect(ctx: &Ctx, session: &Session) -> Result<Response, WebError> {
    session.insert("flash", IN_DELETION).await?;

    Ok(Redirect::to(&domain_paths::admin_forums_url(&ctx.config)).into_response())
}

async fn reload_forums(state: &AppState) -> Result<(), WebError> {
    state.reload_forums().await?;

    Ok(())
}

#[debug_handler]
pub async fn new(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    let position = forums::next_position(&state.pool).await?;

    let data = ForumData {
        guest_access: AccessLevel::None.as_str().to_owned(),
        user_access: AccessLevel::None.as_str().to_owned(),
        forum_type: ForumType::Forum.as_str().to_owned(),
        position: position.to_string(),
        active: true,
        visible: true,
        ..ForumData::default()
    };

    Ok(FormTpl::new(ctx, None, false, data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<ForumForm>,
) -> Result<Response, WebError> {
    let data = ForumData::from(form);
    let mut conn = state.pool.acquire().await?;

    let forum = match forums::create_forum(&data, admin.user_id, &state.config, &mut conn).await {
        Ok(forum) => forum,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, None, false, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    reload_forums(&state).await?;

    session
        .insert("flash", format!("Das Forum „{}“ wurde angelegt.", forum.name))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_forums_url(&ctx.config)).into_response())
}

#[debug_handler]
pub async fn edit(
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

    let slug_locked = has_threads(&state, forum.forum_id).await?;
    let data = ForumData::from_forum(&forum);

    Ok(FormTpl::new(ctx, Some(forum), slug_locked, data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(forum_id): Path<i64>,
    Form(form): Form<ForumForm>,
) -> Result<Response, WebError> {
    let forum = load_forum(&state, forum_id).await?;

    if forum.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    let data = ForumData::from(form);
    let mut conn = state.pool.acquire().await?;

    let updated = match forums::update_forum(forum.forum_id, &data, admin.user_id, &state.config, &mut conn).await {
        Ok(Some(updated)) => updated,
        Ok(None) => return in_deletion_redirect(&ctx, &session).await,

        Err(CoreError::Validation(errors)) => {
            let slug_locked = has_threads(&state, forum.forum_id).await?;
            let page = FormTpl::new(ctx, Some(forum), slug_locked, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    reload_forums(&state).await?;

    session
        .insert("flash", format!("Das Forum „{}“ wurde gespeichert.", updated.name))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_forums_url(&ctx.config)).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/forums/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    forum: Forum,
    threads: i64,
    messages: i64,
    confirmation: String,
    errors: FieldErrors,
}

impl DeleteTpl {
    async fn new(
        state: &AppState,
        ctx: Ctx,
        forum: Forum,
        confirmation: String,
        errors: FieldErrors,
    ) -> Result<Self, WebError> {
        let (threads, messages) = forums::forum_counts(forum.forum_id, &state.pool).await?;

        Ok(Self {
            title: format!("Forum „{}“ löschen", forum.name),
            subnav: forums_subnav(&ctx),
            forum,
            threads,
            messages,
            confirmation,
            errors,
            ctx,
        })
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("forum_{name}")
    }
}

#[debug_handler]
pub async fn delete_confirm(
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

    Ok(DeleteTpl::new(&state, ctx, forum, String::new(), FieldErrors::new())
        .await?
        .into_response())
}

#[derive(Debug, Default, Deserialize)]
pub struct DeleteForm {
    #[serde(default)]
    confirmation: String,
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(forum_id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Result<Response, WebError> {
    let forum = load_forum(&state, forum_id).await?;

    if forum.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    if form.confirmation.trim() != forum.slug {
        let mut errors = FieldErrors::new();
        errors.add("confirmation", "Der eingegebene Slug stimmt nicht überein!");

        let page = DeleteTpl::new(&state, ctx, forum, form.confirmation, errors).await?;
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
    }

    let mut conn = state.pool.acquire().await?;

    let Some(forum) = forums::start_forum_deletion(forum.forum_id, admin.user_id, &mut conn).await? else {
        return in_deletion_redirect(&ctx, &session).await;
    };

    reload_forums(&state).await?;

    session
        .insert("flash", format!("Das Forum „{}“ wird gelöscht.", forum.name))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_forums_url(&ctx.config)).into_response())
}
