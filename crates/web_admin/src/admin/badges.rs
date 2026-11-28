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
use cf_domains::badges::{self, AdminListedBadge, Badge, BadgeData, BadgeMedalType, BadgeType, DeletedBadge};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::AdminSubnav;

fn badges_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neue Medaille", domain_paths::admin_new_badge_url(&ctx.config))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/badges/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    badges: Vec<AdminListedBadge>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let badges = badges::list_admin_badges(&state.pool).await?;

    Ok(IndexTpl {
        title: "Medaillen verwalten",
        subnav: badges_subnav(&ctx),
        badges,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct BadgeForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    order: String,
    #[serde(default)]
    score_needed: String,
    #[serde(default)]
    badge_medal_type: String,
    #[serde(default)]
    badge_type: String,
    #[serde(default)]
    description: String,
}

impl From<BadgeForm> for BadgeData {
    fn from(form: BadgeForm) -> Self {
        Self {
            name: form.name,
            slug: form.slug,
            order: form.order,
            score_needed: form.score_needed,
            badge_medal_type: form.badge_medal_type,
            badge_type: form.badge_type,
            description: form.description,
        }
    }
}

const FIELDS: [(&str, &str); 7] = [
    ("name", "Name"),
    ("slug", "Slug"),
    ("description", "Beschreibung"),
    ("badge_medal_type", "Stufe"),
    ("badge_type", "Art"),
    ("score_needed", "Benötigte Punkte"),
    ("order", "Reihenfolge"),
];

struct Choice {
    value: &'static str,
    label: &'static str,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/badges/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    badge: Option<Badge>,
    system: bool,
    action: String,
    data: BadgeData,
    medals: Vec<Choice>,
    types: Vec<Choice>,
    slug_help: &'static str,
    slug_attributes: &'static str,
    type_help: &'static str,
    errors: FieldErrors,
}

impl FormTpl {
    fn new(ctx: Ctx, badge: Option<Badge>, data: BadgeData, errors: FieldErrors) -> Self {
        let (title, action) = match &badge {
            Some(badge) => (
                format!("Medaille „{}“ bearbeiten", badge.name),
                domain_paths::admin_edit_badge_url(&ctx.config, badge.badge_id),
            ),
            None => ("Neue Medaille".to_owned(), domain_paths::admin_badges_url(&ctx.config)),
        };

        let system_type = badge
            .as_ref()
            .filter(|badge| badge.is_system())
            .map(|badge| badge.badge_type);
        let system = system_type.is_some();

        let medals = BadgeMedalType::ALL
            .into_iter()
            .map(|medal| Choice {
                value: medal.as_str(),
                label: medal.title(),
            })
            .collect();

        let types = BadgeType::ALL
            .into_iter()
            .filter(|badge_type| system_type.is_none_or(|fixed| fixed == *badge_type))
            .map(|badge_type| Choice {
                value: badge_type.as_str(),
                label: badge_type.title(),
            })
            .collect();

        let (slug_help, slug_attributes, type_help) = if system {
            (
                "System-Medaille: Die automatische Vergabe hängt am Slug, er kann nicht geändert werden.",
                "autocomplete=\"off\" readonly",
                "System-Medaille: Die Rechte hängen an der Art, sie kann nicht geändert werden.",
            )
        } else {
            (
                "Teil der Adresse der Medaillen-Seite; erlaubt sind Buchstaben, Ziffern, - und _.",
                "autocomplete=\"off\" pattern=\"[A-Za-z0-9_\\-]+\"",
                "Bis auf „benutzerdefiniert“ kann es jede Art nur einmal geben; sie bestimmt die Rechte der Inhaber.",
            )
        };

        Self {
            title,
            subnav: badges_subnav(&ctx),
            action,
            badge,
            system,
            data,
            medals,
            types,
            slug_help,
            slug_attributes,
            type_help,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("badge_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }
}

async fn load_badge(state: &AppState, badge_id: i64) -> Result<Badge, WebError> {
    badges::get_badge(badge_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

async fn not_found_redirect(ctx: &Ctx, session: &Session) -> Result<Response, WebError> {
    session.insert("flash", "Diese Medaille existiert nicht mehr.").await?;

    Ok(index_redirect(ctx))
}

fn index_redirect(ctx: &Ctx) -> Response {
    Redirect::to(&domain_paths::admin_badges_url(&ctx.config)).into_response()
}

fn edit_redirect(ctx: &Ctx, badge_id: i64) -> Response {
    Redirect::to(&domain_paths::admin_edit_badge_url(&ctx.config, badge_id)).into_response()
}

#[debug_handler]
pub async fn new(ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    Ok(FormTpl::new(ctx, None, BadgeData::default(), FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<BadgeForm>,
) -> Result<Response, WebError> {
    let data = BadgeData::from(form);
    let mut conn = state.pool.acquire().await?;

    let badge = match badges::create_badge(&data, admin.user_id, &mut conn).await {
        Ok(badge) => badge,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, None, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    session
        .insert("flash", format!("Die Medaille „{}“ wurde angelegt.", badge.name))
        .await?;

    Ok(edit_redirect(&ctx, badge.badge_id))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(badge_id): Path<i64>,
) -> Result<Response, WebError> {
    let badge = load_badge(&state, badge_id).await?;
    let data = BadgeData::from_badge(&badge);

    Ok(FormTpl::new(ctx, Some(badge), data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(badge_id): Path<i64>,
    Form(form): Form<BadgeForm>,
) -> Result<Response, WebError> {
    let badge = load_badge(&state, badge_id).await?;
    let data = BadgeData::from(form);
    let mut conn = state.pool.acquire().await?;

    let (updated, effects) = match badges::update_badge(badge.badge_id, &data, admin.user_id, &mut conn).await {
        Ok(Some(updated)) => updated,
        Ok(None) => return not_found_redirect(&ctx, &session).await,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, Some(badge), data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Medaille „{}“ wurde gespeichert.", updated.name))
        .await?;

    Ok(edit_redirect(&ctx, updated.badge_id))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/badges/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    badge: Badge,
    holders: i64,
}

async fn system_redirect(ctx: &Ctx, session: &Session) -> Result<Response, WebError> {
    session
        .insert("flash", "System-Medaillen können nicht gelöscht werden.")
        .await?;

    Ok(index_redirect(ctx))
}

async fn confirm_page(state: &AppState, ctx: Ctx, session: &Session, badge_id: i64) -> Result<Response, WebError> {
    let badge = load_badge(state, badge_id).await?;

    if badge.is_system() {
        return system_redirect(&ctx, session).await;
    }

    let holders = badges::badge_holder_count(badge.badge_id, &state.pool).await?;

    Ok(DeleteTpl {
        title: format!("Medaille „{}“ löschen", badge.name),
        subnav: badges_subnav(&ctx),
        badge,
        holders,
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
    Path(badge_id): Path<i64>,
    Form(input): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    if !input.confirmed() {
        return confirm_page(&state, ctx, &session, badge_id).await;
    }

    let mut conn = state.pool.acquire().await?;

    let (badge, effects) = match badges::delete_badge(badge_id, admin.user_id, &mut conn).await? {
        Some(DeletedBadge::Deleted(badge, effects)) => (badge, effects),
        Some(DeletedBadge::System(_)) => return system_redirect(&ctx, &session).await,
        None => return not_found_redirect(&ctx, &session).await,
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Die Medaille „{}“ wurde gelöscht.", badge.name))
        .await?;

    Ok(index_redirect(&ctx))
}
