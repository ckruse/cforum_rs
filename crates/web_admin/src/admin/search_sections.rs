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
use cf_domains::search::sections::{self, AdminListedSection, SearchSection, SectionData, SectionType};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers;
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::{AdminSubnav, section_type_label};

const ON: &str = "true";
const OFF: &str = "false";
const IN_DELETION: &str = "Dieser Suchbereich wird gerade gelöscht.";

fn sections_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neuer Suchbereich", domain_paths::admin_new_search_section_url(&ctx.config))
}

fn edit_url(ctx: &Ctx, search_section_id: i32) -> String {
    domain_paths::admin_edit_search_section_url(&ctx.config, i64::from(search_section_id))
}

fn delete_url(ctx: &Ctx, search_section_id: i32) -> String {
    domain_paths::admin_delete_search_section_url(&ctx.config, i64::from(search_section_id))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/search_sections/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    sections: Vec<AdminListedSection>,
}

impl IndexTpl {
    fn kind(&self, section: &AdminListedSection) -> &'static str {
        section_type_label(section.section_type)
    }

    fn edit_url(&self, section: &AdminListedSection) -> String {
        edit_url(&self.ctx, section.search_section_id)
    }

    fn delete_url(&self, section: &AdminListedSection) -> String {
        delete_url(&self.ctx, section.search_section_id)
    }
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let sections = sections::list_admin_sections(&state.pool).await?;

    Ok(IndexTpl {
        title: "Suchbereiche verwalten",
        subnav: sections_subnav(&ctx),
        sections,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct SectionForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    position: String,
    #[serde(default)]
    section_type: String,
    #[serde(default)]
    forum_id: String,
    #[serde(default)]
    active_by_default: Vec<String>,
}

impl From<SectionForm> for SectionData {
    fn from(form: SectionForm) -> Self {
        Self {
            active_by_default: form.active_by_default.iter().any(|value| value == ON),
            name: form.name,
            position: form.position,
            section_type: form.section_type,
            forum_id: form.forum_id,
        }
    }
}

const FIELDS: [(&str, &str); 4] = [
    ("name", "Name"),
    ("section_type", "Art"),
    ("forum_id", "Forum"),
    ("position", "Position"),
];

struct Choice {
    value: String,
    label: String,
    taken: bool,
}

struct Locked {
    kind: &'static str,
    forum: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/search_sections/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    section: Option<SearchSection>,
    locked: Option<Locked>,
    action: String,
    data: SectionData,
    active_by_default: &'static str,
    kinds: Vec<Choice>,
    forums: Vec<Choice>,
    errors: FieldErrors,
}

impl FormTpl {
    async fn new(
        state: &AppState,
        ctx: Ctx,
        section: Option<SearchSection>,
        data: SectionData,
        errors: FieldErrors,
    ) -> Result<Self, WebError> {
        let (title, action) = match &section {
            Some(section) => {
                (format!("Suchbereich „{}“ bearbeiten", section.name), edit_url(&ctx, section.search_section_id))
            }
            None => ("Neuer Suchbereich".to_owned(), domain_paths::admin_search_sections_url(&ctx.config)),
        };

        let current_id = section.as_ref().map(|section| section.search_section_id);
        let existing = state.search_sections();
        let forums = state.forums();

        let locked = match &section {
            Some(section) if sections::section_document_count(section.search_section_id, &state.pool).await? > 0 => {
                let forum = section
                    .forum_id
                    .and_then(|forum_id| forums.iter().find(|forum| forum.forum_id == forum_id))
                    .map(|forum| forum.name.clone())
                    .unwrap_or_else(|| "kein Forum".to_owned());

                Some(Locked {
                    kind: section_type_label(section.section_type),
                    forum,
                })
            }

            _ => None,
        };

        let kinds = SectionType::ALL
            .into_iter()
            .map(|kind| Choice {
                value: kind.as_str().to_owned(),
                label: section_type_label(kind).to_owned(),
                taken: kind == SectionType::Cites
                    && existing.iter().any(|other| {
                        other.section_type == SectionType::Cites && Some(other.search_section_id) != current_id
                    }),
            })
            .collect();

        let forums = forums
            .iter()
            .map(|forum| Choice {
                value: forum.forum_id.to_string(),
                label: forum.name.clone(),
                taken: existing
                    .iter()
                    .any(|other| other.forum_id == Some(forum.forum_id) && Some(other.search_section_id) != current_id),
            })
            .collect();

        Ok(Self {
            title,
            subnav: sections_subnav(&ctx),
            action,
            locked,
            active_by_default: if data.active_by_default { ON } else { OFF },
            kinds,
            forums,
            section,
            data,
            errors,
            ctx,
        })
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("section_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }

    fn delete_url(&self, section: &SearchSection) -> String {
        delete_url(&self.ctx, section.search_section_id)
    }
}

async fn load_section(state: &AppState, search_section_id: i32) -> Result<SearchSection, WebError> {
    sections::get_section(search_section_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

async fn in_deletion_redirect(ctx: &Ctx, session: &Session) -> Result<Response, WebError> {
    session.insert("flash", IN_DELETION).await?;

    Ok(index_redirect(ctx))
}

fn index_redirect(ctx: &Ctx) -> Response {
    Redirect::to(&domain_paths::admin_search_sections_url(&ctx.config)).into_response()
}

#[debug_handler]
pub async fn new(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    let position = sections::next_position(&state.pool).await?;

    let data = SectionData {
        section_type: SectionType::Forum.as_str().to_owned(),
        position: position.to_string(),
        ..SectionData::default()
    };

    Ok(FormTpl::new(&state, ctx, None, data, FieldErrors::new())
        .await?
        .into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<SectionForm>,
) -> Result<Response, WebError> {
    let data = SectionData::from(form);
    let mut conn = state.pool.acquire().await?;

    let section = match sections::create_section(&data, admin.user_id, &mut conn).await {
        Ok(section) => section,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(&state, ctx, None, data, errors).await?;
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    state.reload_search_sections().await?;

    session
        .insert("flash", format!("Der Suchbereich „{}“ wurde angelegt.", section.name))
        .await?;

    Ok(index_redirect(&ctx))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    session: Session,
    Path(search_section_id): Path<i32>,
) -> Result<Response, WebError> {
    let section = load_section(&state, search_section_id).await?;

    if section.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    let data = SectionData::from_section(&section);

    Ok(FormTpl::new(&state, ctx, Some(section), data, FieldErrors::new())
        .await?
        .into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(search_section_id): Path<i32>,
    Form(form): Form<SectionForm>,
) -> Result<Response, WebError> {
    let section = load_section(&state, search_section_id).await?;

    if section.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    let data = SectionData::from(form);
    let mut conn = state.pool.acquire().await?;

    let updated = match sections::update_section(section.search_section_id, &data, admin.user_id, &mut conn).await {
        Ok(Some(updated)) => updated,
        Ok(None) => return in_deletion_redirect(&ctx, &session).await,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(&state, ctx, Some(section), data, errors).await?;
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    state.reload_search_sections().await?;

    session
        .insert("flash", format!("Der Suchbereich „{}“ wurde gespeichert.", updated.name))
        .await?;

    Ok(index_redirect(&ctx))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/search_sections/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    section: SearchSection,
    documents: i64,
}

impl DeleteTpl {
    fn is_forum(&self) -> bool {
        self.section.section_type == SectionType::Forum
    }

    fn delete_url(&self) -> String {
        delete_url(&self.ctx, self.section.search_section_id)
    }

    fn edit_url(&self) -> String {
        edit_url(&self.ctx, self.section.search_section_id)
    }
}

#[debug_handler]
pub async fn delete_confirm(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    session: Session,
    Path(search_section_id): Path<i32>,
) -> Result<Response, WebError> {
    let section = load_section(&state, search_section_id).await?;

    if section.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    let documents = sections::section_document_count(section.search_section_id, &state.pool).await?;

    Ok(DeleteTpl {
        title: format!("Suchbereich „{}“ löschen", section.name),
        subnav: sections_subnav(&ctx),
        section,
        documents,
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
    Path(search_section_id): Path<i32>,
) -> Result<Response, WebError> {
    let section = load_section(&state, search_section_id).await?;

    if section.in_deletion {
        return in_deletion_redirect(&ctx, &session).await;
    }

    let mut conn = state.pool.acquire().await?;

    let Some(section) = sections::start_section_deletion(section.search_section_id, admin.user_id, &mut conn).await?
    else {
        return in_deletion_redirect(&ctx, &session).await;
    };

    state.reload_search_sections().await?;

    session
        .insert("flash", format!("Der Suchbereich „{}“ wird gelöscht.", section.name))
        .await?;

    Ok(index_redirect(&ctx))
}
