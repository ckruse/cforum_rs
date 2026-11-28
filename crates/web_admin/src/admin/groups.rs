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

use std::sync::Arc;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::forums::Forum;
use cf_domains::groups::{self, AdminListedGroup, Group, GroupData, GroupMember, PermissionRow, PermissionType};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::{AdminSubnav, permission_label};

fn groups_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neue Gruppe", domain_paths::admin_new_group_url(&ctx.config))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/groups/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    groups: Vec<AdminListedGroup>,
}

impl IndexTpl {
    fn updated(&self, group: &AdminListedGroup) -> String {
        helpers::posting_date_post(&self.ctx, &group.updated_at)
    }

    fn updated_iso(&self, group: &AdminListedGroup) -> String {
        helpers::iso_datetime(&group.updated_at)
    }
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let groups = groups::list_admin_groups(&state.pool).await?;

    Ok(IndexTpl {
        title: "Gruppen verwalten",
        subnav: groups_subnav(&ctx),
        groups,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct GroupForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    user_ids: Vec<i64>,
    #[serde(default)]
    permission_forum: Vec<String>,
    #[serde(default)]
    permission: Vec<String>,
}

impl From<GroupForm> for GroupData {
    fn from(form: GroupForm) -> Self {
        let permissions = form
            .permission_forum
            .into_iter()
            .zip(form.permission)
            .filter(|(forum_id, _)| !forum_id.trim().is_empty())
            .map(|(forum_id, permission)| PermissionRow { forum_id, permission })
            .collect();

        Self {
            name: form.name,
            user_ids: form.user_ids,
            permissions,
        }
    }
}

const FIELDS: [(&str, &str); 3] = [
    ("name", "Name"),
    ("members", "Mitglieder"),
    ("permissions", "Forenrechte"),
];

struct Choice {
    value: &'static str,
    label: &'static str,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/groups/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    group: Option<Group>,
    action: String,
    data: GroupData,
    members: Vec<GroupMember>,
    blank_row: PermissionRow,
    forums: Arc<Vec<Arc<Forum>>>,
    permissions: Vec<Choice>,
    errors: FieldErrors,
}

impl FormTpl {
    fn new(
        state: &AppState,
        ctx: Ctx,
        group: Option<Group>,
        members: Vec<GroupMember>,
        data: GroupData,
        errors: FieldErrors,
    ) -> Self {
        let (title, action) = match &group {
            Some(group) => (
                format!("Gruppe „{}“ bearbeiten", group.name),
                domain_paths::admin_edit_group_url(&ctx.config, group.group_id),
            ),
            None => ("Neue Gruppe".to_owned(), domain_paths::admin_groups_url(&ctx.config)),
        };

        let permissions = PermissionType::GROUP
            .into_iter()
            .map(|permission| Choice {
                value: permission.as_str(),
                label: permission_label(permission),
            })
            .collect();

        Self {
            title,
            subnav: groups_subnav(&ctx),
            action,
            group,
            members,
            blank_row: PermissionRow::default(),
            forums: state.forums(),
            permissions,
            data,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("group_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }

    fn avatar(&self, member: &GroupMember) -> Option<String> {
        domain_paths::avatar_url(&self.ctx.config, Some(member))
    }

    fn forum_selected(&self, row: &PermissionRow, forum: &Forum) -> bool {
        row.forum_id == forum.forum_id.to_string()
    }
}

async fn load_group(state: &AppState, group_id: i64) -> Result<Group, WebError> {
    groups::get_group(group_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

async fn not_found_redirect(ctx: &Ctx, session: &Session) -> Result<Response, WebError> {
    session.insert("flash", "Diese Gruppe existiert nicht mehr.").await?;

    Ok(Redirect::to(&domain_paths::admin_groups_url(&ctx.config)).into_response())
}

fn edit_redirect(ctx: &Ctx, group_id: i64) -> Response {
    Redirect::to(&domain_paths::admin_edit_group_url(&ctx.config, group_id)).into_response()
}

#[debug_handler]
pub async fn new(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    Ok(FormTpl::new(&state, ctx, None, Vec::new(), GroupData::default(), FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<GroupForm>,
) -> Result<Response, WebError> {
    let data = GroupData::from(form);
    let mut conn = state.pool.acquire().await?;

    let (group, effects) = match groups::create_group(&data, admin.user_id, &mut conn).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let members = groups::list_members_by_ids(&data.user_ids, &state.pool).await?;
            let page = FormTpl::new(&state, ctx, None, members, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Gruppe „{}“ wurde angelegt.", group.name))
        .await?;

    Ok(edit_redirect(&ctx, group.group_id))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(group_id): Path<i64>,
) -> Result<Response, WebError> {
    let group = load_group(&state, group_id).await?;

    let (members, permissions) = tokio::try_join!(
        groups::list_group_members(group.group_id, &state.pool),
        groups::list_group_permissions(group.group_id, &state.pool),
    )?;

    let data = GroupData::from_group(&group, &members, &permissions);

    Ok(FormTpl::new(&state, ctx, Some(group), members, data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(group_id): Path<i64>,
    Form(form): Form<GroupForm>,
) -> Result<Response, WebError> {
    let group = load_group(&state, group_id).await?;
    let data = GroupData::from(form);
    let mut conn = state.pool.acquire().await?;

    let (updated, effects) = match groups::update_group(group.group_id, &data, admin.user_id, &mut conn).await {
        Ok(Some(updated)) => updated,
        Ok(None) => return not_found_redirect(&ctx, &session).await,

        Err(CoreError::Validation(errors)) => {
            let members = groups::list_members_by_ids(&data.user_ids, &state.pool).await?;
            let page = FormTpl::new(&state, ctx, Some(group), members, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Gruppe „{}“ wurde gespeichert.", updated.name))
        .await?;

    Ok(edit_redirect(&ctx, updated.group_id))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/groups/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    group: Group,
    members: i64,
    permissions: i64,
}

async fn confirm_page(state: &AppState, ctx: Ctx, group_id: i64) -> Result<Response, WebError> {
    let group = load_group(state, group_id).await?;
    let (members, permissions) = groups::group_counts(group.group_id, &state.pool).await?;

    Ok(DeleteTpl {
        title: format!("Gruppe „{}“ löschen", group.name),
        subnav: groups_subnav(&ctx),
        group,
        members,
        permissions,
        ctx,
    }
    .into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(group_id): Path<i64>,
    Form(input): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    if !input.confirmed() {
        return confirm_page(&state, ctx, group_id).await;
    }

    let mut conn = state.pool.acquire().await?;

    let Some((group, effects)) = groups::delete_group(group_id, admin.user_id, &mut conn).await? else {
        return not_found_redirect(&ctx, &session).await;
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Gruppe „{}“ wurde gelöscht.", group.name))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_groups_url(&ctx.config)).into_response())
}
