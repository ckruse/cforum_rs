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
use cf_domains::badges::{self, AdminListedBadge, AdminListedBadgeGroup, BadgeGroupData, BadgeGroupRecord};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::AdminSubnav;

fn badge_groups_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neue Medaillen-Gruppe", domain_paths::admin_new_badge_group_url(&ctx.config))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/badge_groups/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    groups: Vec<AdminListedBadgeGroup>,
}

impl IndexTpl {
    fn updated(&self, group: &AdminListedBadgeGroup) -> String {
        helpers::posting_date_post(&self.ctx, &group.updated_at)
    }

    fn updated_iso(&self, group: &AdminListedBadgeGroup) -> String {
        helpers::iso_datetime(&group.updated_at)
    }
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let groups = badges::list_admin_badge_groups(&state.pool).await?;

    Ok(IndexTpl {
        title: "Medaillen-Gruppen verwalten",
        subnav: badge_groups_subnav(&ctx),
        groups,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct BadgeGroupForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    badge_ids: Vec<i64>,
}

impl From<BadgeGroupForm> for BadgeGroupData {
    fn from(form: BadgeGroupForm) -> Self {
        Self {
            name: form.name,
            badge_ids: form.badge_ids,
        }
    }
}

const FIELDS: [(&str, &str); 2] = [("name", "Name"), ("badges", "Medaillen")];

#[derive(Template, WebTemplate)]
#[template(path = "admin/badge_groups/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    group: Option<BadgeGroupRecord>,
    action: String,
    data: BadgeGroupData,
    badges: Vec<AdminListedBadge>,
    errors: FieldErrors,
}

impl FormTpl {
    fn new(
        ctx: Ctx,
        group: Option<BadgeGroupRecord>,
        badges: Vec<AdminListedBadge>,
        data: BadgeGroupData,
        errors: FieldErrors,
    ) -> Self {
        let (title, action) = match &group {
            Some(group) => (
                format!("Medaillen-Gruppe „{}“ bearbeiten", group.name),
                domain_paths::admin_edit_badge_group_url(&ctx.config, group.badge_group_id),
            ),
            None => ("Neue Medaillen-Gruppe".to_owned(), domain_paths::admin_badge_groups_url(&ctx.config)),
        };

        Self {
            title,
            subnav: badge_groups_subnav(&ctx),
            action,
            group,
            data,
            badges,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("badge_group_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }

    fn badge_checked(&self, badge: &AdminListedBadge) -> bool {
        self.data.badge_ids.contains(&badge.badge_id)
    }
}

async fn load_group(state: &AppState, badge_group_id: i64) -> Result<BadgeGroupRecord, WebError> {
    badges::get_badge_group(badge_group_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

async fn not_found_redirect(ctx: &Ctx, session: &Session) -> Result<Response, WebError> {
    session
        .insert("flash", "Diese Medaillen-Gruppe existiert nicht mehr.")
        .await?;

    Ok(index_redirect(ctx))
}

fn index_redirect(ctx: &Ctx) -> Response {
    Redirect::to(&domain_paths::admin_badge_groups_url(&ctx.config)).into_response()
}

fn edit_redirect(ctx: &Ctx, badge_group_id: i64) -> Response {
    Redirect::to(&domain_paths::admin_edit_badge_group_url(&ctx.config, badge_group_id)).into_response()
}

#[debug_handler]
pub async fn new(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    let badges = badges::list_admin_badges(&state.pool).await?;

    Ok(FormTpl::new(ctx, None, badges, BadgeGroupData::default(), FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<BadgeGroupForm>,
) -> Result<Response, WebError> {
    let data = BadgeGroupData::from(form);
    let mut conn = state.pool.acquire().await?;

    let (group, effects) = match badges::create_badge_group(&data, admin.user_id, &mut conn).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let badges = badges::list_admin_badges(&state.pool).await?;
            let page = FormTpl::new(ctx, None, badges, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Medaillen-Gruppe „{}“ wurde angelegt.", group.name))
        .await?;

    Ok(edit_redirect(&ctx, group.badge_group_id))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(badge_group_id): Path<i64>,
) -> Result<Response, WebError> {
    let group = load_group(&state, badge_group_id).await?;

    let (badges, badge_ids) = tokio::try_join!(
        badges::list_admin_badges(&state.pool),
        badges::list_group_badge_ids(group.badge_group_id, &state.pool),
    )?;

    let data = BadgeGroupData::from_group(&group, badge_ids);

    Ok(FormTpl::new(ctx, Some(group), badges, data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(badge_group_id): Path<i64>,
    Form(form): Form<BadgeGroupForm>,
) -> Result<Response, WebError> {
    let group = load_group(&state, badge_group_id).await?;
    let data = BadgeGroupData::from(form);
    let mut conn = state.pool.acquire().await?;

    let result = badges::update_badge_group(group.badge_group_id, &data, admin.user_id, &mut conn).await;

    let (updated, effects) = match result {
        Ok(Some(updated)) => updated,
        Ok(None) => return not_found_redirect(&ctx, &session).await,

        Err(CoreError::Validation(errors)) => {
            let badges = badges::list_admin_badges(&state.pool).await?;
            let page = FormTpl::new(ctx, Some(group), badges, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Medaillen-Gruppe „{}“ wurde gespeichert.", updated.name))
        .await?;

    Ok(edit_redirect(&ctx, updated.badge_group_id))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/badge_groups/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    group: BadgeGroupRecord,
    badges: i64,
}

async fn confirm_page(state: &AppState, ctx: Ctx, badge_group_id: i64) -> Result<Response, WebError> {
    let group = load_group(state, badge_group_id).await?;
    let badges = badges::badge_group_badge_count(group.badge_group_id, &state.pool).await?;

    Ok(DeleteTpl {
        title: format!("Medaillen-Gruppe „{}“ löschen", group.name),
        subnav: badge_groups_subnav(&ctx),
        group,
        badges,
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
    Path(badge_group_id): Path<i64>,
    Form(input): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    if !input.confirmed() {
        return confirm_page(&state, ctx, badge_group_id).await;
    }

    let mut conn = state.pool.acquire().await?;

    let Some((group, effects)) = badges::delete_badge_group(badge_group_id, admin.user_id, &mut conn).await? else {
        return not_found_redirect(&ctx, &session).await;
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Medaillen-Gruppe „{}“ wurde gelöscht.", group.name))
        .await?;

    Ok(index_redirect(&ctx))
}
