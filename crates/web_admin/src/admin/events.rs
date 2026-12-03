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
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Extension, debug_handler};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::events::{self, AdminEventColumn, Event, EventData};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::csp::Geocoder;
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput, PageLink};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::view_options::ViewOptions;
use crate::views::admin::{AdminEventRow, AdminSubnav, EVENT_COLUMNS, admin_event_row, event_sort_headers};
use crate::views::users::SortHeader;

const EVENTS_PER_PAGE: i64 = 50;
const ON: &str = "true";
const OFF: &str = "false";

fn events_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx).with_action("Neuer Termin", domain_paths::admin_new_event_url(&ctx.config))
}

fn edit_url(ctx: &Ctx, event_id: i64) -> String {
    domain_paths::admin_edit_event_url(&ctx.config, event_id)
}

fn delete_url(ctx: &Ctx, event_id: i64) -> String {
    domain_paths::admin_delete_event_url(&ctx.config, event_id)
}

fn index_redirect(ctx: &Ctx) -> Response {
    Redirect::to(&domain_paths::admin_events_url(&ctx.config)).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct IndexParams {
    #[serde(default)]
    s: String,
    #[serde(default)]
    sort: AdminEventColumn,
    #[serde(default)]
    dir: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/events/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    term: String,
    sort: &'static str,
    descending: bool,
    total: i64,
    headers: Vec<SortHeader>,
    events: Vec<AdminEventRow>,
    page_links: Vec<PageLink>,
}

impl IndexTpl {
    fn sort_options(&self) -> Vec<(&'static str, &'static str)> {
        EVENT_COLUMNS
            .iter()
            .map(|&(column, label, _)| (column.as_str(), label))
            .collect()
    }
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    _: Admin,
    Query(params): Query<IndexParams>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let term = params.s.trim().to_owned();
    let descending = params.dir != "asc";
    let search = if term.is_empty() { None } else { Some(term.as_str()) };

    let mut conn = state.pool.acquire().await?;
    let events = events::list_admin_events(search, params.sort, descending, page, EVENTS_PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let dir = if descending { "desc" } else { "asc" };
    let page_links = helpers::pagination(
        page,
        events.pages,
        &domain_paths::admin_events_url(&ctx.config),
        &ctx.url_flags,
        &[("s", search), ("sort", Some(params.sort.as_str())), ("dir", Some(dir))],
    );

    Ok(IndexTpl {
        title: "Termine verwalten",
        subnav: events_subnav(&ctx),
        headers: event_sort_headers(&ctx, &term, params.sort, descending),
        sort: params.sort.as_str(),
        descending,
        total: events.total,
        events: events
            .events
            .into_iter()
            .map(|event| admin_event_row(&ctx, event))
            .collect(),
        page_links,
        term,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct EventForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    location: String,
    #[serde(default)]
    remove_maps_link: Vec<String>,
    #[serde(default)]
    latitude: String,
    #[serde(default)]
    longitude: String,
    #[serde(default)]
    start_date: String,
    #[serde(default)]
    end_date: String,
    #[serde(default)]
    visible: Vec<String>,
}

impl From<EventForm> for EventData {
    fn from(form: EventForm) -> Self {
        Self {
            visible: form.visible.iter().any(|value| value == ON),
            name: form.name,
            description: form.description,
            location: form.location,
            remove_maps_link: form.remove_maps_link.iter().any(|value| value == ON),
            latitude: form.latitude,
            longitude: form.longitude,
            start_date: form.start_date,
            end_date: form.end_date,
        }
    }
}

const FIELDS: [(&str, &str); 7] = [
    ("name", "Name"),
    ("start_date", "Start-Datum"),
    ("end_date", "End-Datum"),
    ("description", "Beschreibung"),
    ("location", "Ort"),
    ("latitude", "Breitengrad"),
    ("longitude", "Längengrad"),
];

#[derive(Template, WebTemplate)]
#[template(path = "admin/events/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    event: Option<Event>,
    action: String,
    data: EventData,
    errors: FieldErrors,
}

impl FormTpl {
    fn new(ctx: Ctx, event: Option<Event>, data: EventData, errors: FieldErrors) -> Self {
        let (title, action) = match &event {
            Some(event) => (format!("Termin „{}“ bearbeiten", event.name), edit_url(&ctx, event.event_id)),
            None => ("Neuer Termin".to_owned(), domain_paths::admin_events_url(&ctx.config)),
        };

        Self {
            title,
            subnav: events_subnav(&ctx),
            action,
            event,
            data,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("event_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }

    fn visible(&self) -> &'static str {
        if self.data.visible { ON } else { OFF }
    }

    fn remove_maps_link(&self) -> &'static str {
        if self.data.remove_maps_link { ON } else { OFF }
    }

    fn legacy_map_link(&self) -> Option<&str> {
        self.event
            .as_ref()
            .and_then(cf_web_base::views::events::legacy_map_link)
    }

    fn event_url(&self, event: &Event) -> String {
        domain_paths::event_url(&self.ctx.config, event.event_id)
    }

    fn delete_url(&self, event: &Event) -> String {
        delete_url(&self.ctx, event.event_id)
    }
}

async fn load_event(state: &AppState, event_id: i64) -> Result<Event, WebError> {
    events::get_event(event_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

#[debug_handler]
pub async fn new(ctx: Ctx, _: Admin) -> Result<Response, WebError> {
    Ok((Extension(Geocoder), FormTpl::new(ctx, None, EventData::default(), FieldErrors::new())).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<EventForm>,
) -> Result<Response, WebError> {
    let data = EventData::from(form);
    let mut conn = state.pool.acquire().await?;

    let event = match events::create_event(&data, admin.user_id, &mut conn).await {
        Ok(event) => event,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, None, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, Extension(Geocoder), page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    session
        .insert("flash", format!("Der Termin „{}“ wurde angelegt.", event.name))
        .await?;

    Ok(index_redirect(&ctx))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(event_id): Path<i64>,
) -> Result<Response, WebError> {
    let event = load_event(&state, event_id).await?;
    let data = EventData::from_event(&event);

    Ok((Extension(Geocoder), FormTpl::new(ctx, Some(event), data, FieldErrors::new())).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(event_id): Path<i64>,
    Form(form): Form<EventForm>,
) -> Result<Response, WebError> {
    let event = load_event(&state, event_id).await?;
    let data = EventData::from(form);
    let mut conn = state.pool.acquire().await?;

    let updated = match events::update_event(event.event_id, &data, admin.user_id, &mut conn).await {
        Ok(Some(updated)) => updated,
        Ok(None) => return Err(WebError::NotFound),

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, Some(event), data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, Extension(Geocoder), page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    session
        .insert("flash", format!("Der Termin „{}“ wurde gespeichert.", updated.name))
        .await?;

    Ok(index_redirect(&ctx))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/events/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    event: Event,
}

impl DeleteTpl {
    fn delete_url(&self) -> String {
        delete_url(&self.ctx, self.event.event_id)
    }

    fn edit_url(&self) -> String {
        edit_url(&self.ctx, self.event.event_id)
    }
}

async fn confirm_page(state: &AppState, ctx: Ctx, event_id: i64) -> Result<Response, WebError> {
    let event = load_event(state, event_id).await?;

    Ok(DeleteTpl {
        title: format!("Termin „{}“ löschen", event.name),
        subnav: events_subnav(&ctx),
        event,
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
    Path(event_id): Path<i64>,
    Form(input): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    if !input.confirmed() {
        return confirm_page(&state, ctx, event_id).await;
    }

    let mut conn = state.pool.acquire().await?;

    let Some(event) = events::delete_event(event_id, admin.user_id, &mut conn).await? else {
        return Err(WebError::NotFound);
    };

    session
        .insert("flash", format!("Der Termin „{}“ wurde gelöscht.", event.name))
        .await?;

    Ok(index_redirect(&ctx))
}
