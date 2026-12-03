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
use cf_domains::events::{self, Attendee, AttendeeData, Event, PER_PAGE};
use cf_domains::policies::{AttendEvent, ChangeAttendee, Policy, SeeEvent};
use cf_domains::{AppState, accounts, paths as domain_paths};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::robots;
use crate::spam::{self, FormCheck};
use crate::view_options::ViewOptions;
use crate::views::events::{AttendeeView, EventRow, EventView, attendee_count, attendee_view, event_row, event_view};

#[derive(Template, WebTemplate)]
#[template(path = "events/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    events: Vec<EventRow>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, vopts: ViewOptions) -> Result<Response, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let count = events::count_visible(&state.pool).await?;
    let pages = ((count + PER_PAGE - 1) / PER_PAGE).max(1);

    if page > pages {
        return Err(WebError::NotFound);
    }

    let rows = events::list_visible(PER_PAGE, (page - 1) * PER_PAGE, &state.pool).await?;
    let base_url = domain_paths::events_url(&ctx.config);
    let page_links = helpers::pagination(page, pages, &base_url, &ctx.url_flags, &[]);

    Ok(IndexTpl {
        title: "Termine",
        events: rows.into_iter().map(|event| event_row(&ctx, event)).collect(),
        page_links,
        ctx,
    }
    .into_response())
}

async fn visible_event(state: &AppState, ctx: &Ctx, event_id: i64) -> Result<Event, WebError> {
    let event = events::get_event(event_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    if !SeeEvent::new(ctx.actor(), &event).allowed() {
        return Err(WebError::NotFound);
    }

    Ok(event)
}

async fn attending(state: &AppState, ctx: &Ctx, event: &Event) -> Result<bool, WebError> {
    let Some(user) = &ctx.current_user else {
        return Ok(false);
    };

    Ok(events::attends(event.event_id, user.user_id, &state.pool).await?)
}

#[derive(Template, WebTemplate)]
#[template(path = "events/show.html.j2")]
struct ShowTpl {
    ctx: Ctx,
    title: String,
    event: EventView,
    attendees: Vec<AttendeeView>,
    attendees_heading: String,
    attend_url: Option<String>,
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, Path(event_id): Path<i64>) -> Result<Response, WebError> {
    let event = visible_event(&state, &ctx, event_id).await?;
    let attendees = events::list_attendees(event.event_id, &state.pool).await?;
    let user_ids: Vec<i64> = attendees.iter().filter_map(|attendee| attendee.user_id).collect();
    let authors = accounts::load_authors(&user_ids, &state.pool).await?;
    let attending = attending(&state, &ctx, &event).await?;

    let today = cf_core::time::today();

    let attend_url = if AttendEvent::new(&event, attending, today).allowed() {
        Some(domain_paths::new_attendee_url(&ctx.config, event.event_id))
    } else {
        None
    };

    Ok(ShowTpl {
        title: event.name.clone(),
        attendees_heading: attendee_count(attendees.len()),
        attendees: attendees
            .into_iter()
            .map(|attendee| {
                let author = attendee.user_id.and_then(|user_id| authors.get(&user_id));
                attendee_view(&ctx, &event, attendee, author.map(AsRef::as_ref), today)
            })
            .collect(),
        event: event_view(&ctx, event),
        attend_url,
        ctx,
    }
    .into_response())
}

#[derive(Debug, Deserialize)]
pub struct AttendeeForm {
    #[serde(default, deserialize_with = "detrim::string")]
    name: String,
    #[serde(default, deserialize_with = "detrim::string")]
    starts_at: String,
    #[serde(default, deserialize_with = "detrim::string")]
    seats: String,
    #[serde(default, deserialize_with = "detrim::string")]
    planned_start: String,
    #[serde(default, deserialize_with = "detrim::string")]
    planned_arrival: String,
    #[serde(default, deserialize_with = "detrim::string")]
    planned_leave: String,
    #[serde(default, deserialize_with = "detrim::string")]
    comment: String,
    #[serde(default)]
    homepage: String,
}

impl From<AttendeeForm> for AttendeeData {
    fn from(form: AttendeeForm) -> Self {
        AttendeeData {
            name: form.name,
            starts_at: form.starts_at,
            seats: form.seats,
            planned_start: form.planned_start,
            planned_arrival: form.planned_arrival,
            planned_leave: form.planned_leave,
            comment: form.comment,
        }
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "events/attendee_form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    action_url: String,
    cancel_url: String,
    with_name: bool,
    honeypot: bool,
    data: AttendeeData,
    errors: FieldErrors,
}

impl FormTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("attendee_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        [
            ("name", "Name"),
            ("starts_at", "Start-Ort"),
            ("seats", "Sitzplätze"),
            ("planned_start", "Geplanter Reisebeginn"),
            ("planned_arrival", "Geplante Ankunft"),
            ("planned_leave", "Geplante Abreise"),
            ("comment", "Kommentar"),
        ]
        .into_iter()
        .filter(|(name, _)| !self.errors.get(name).is_empty())
        .collect()
    }
}

fn new_form(ctx: Ctx, event: &Event, data: AttendeeData, errors: FieldErrors) -> FormTpl {
    let guest = ctx.current_user.is_none();

    FormTpl {
        title: format!("An „{}“ teilnehmen", event.name),
        action_url: domain_paths::attendees_url(&ctx.config, event.event_id),
        cancel_url: domain_paths::event_url(&ctx.config, event.event_id),
        with_name: guest,
        honeypot: guest,
        ctx,
        data,
        errors,
    }
}

fn edit_form(ctx: Ctx, event: &Event, attendee: &Attendee, data: AttendeeData, errors: FieldErrors) -> FormTpl {
    FormTpl {
        title: format!("Anmeldung von „{}“ zu „{}“ bearbeiten", attendee.name, event.name),
        action_url: domain_paths::attendee_url(&ctx.config, event.event_id, attendee.attendee_id),
        cancel_url: domain_paths::event_url(&ctx.config, event.event_id),
        with_name: attendee.user_id.is_none(),
        honeypot: false,
        ctx,
        data,
        errors,
    }
}

async fn already_attending(ctx: &Ctx, session: &Session, event: &Event) -> Result<Response, WebError> {
    session
        .insert("flash", "Sie sind für diesen Termin bereits angemeldet.")
        .await?;

    Ok(Redirect::to(&domain_paths::event_url(&ctx.config, event.event_id)).into_response())
}

#[debug_handler]
pub async fn new(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    Path(event_id): Path<i64>,
) -> Result<Response, WebError> {
    let event = visible_event(&state, &ctx, event_id).await?;

    if attending(&state, &ctx, &event).await? {
        return already_attending(&ctx, &session, &event).await;
    }

    AttendEvent::new(&event, false, cf_core::time::today()).check()?;

    if ctx.current_user.is_none() {
        let url = domain_paths::attendees_url(&ctx.config, event.event_id);
        spam::EVENT_ATTENDEE.start_at(&cookies, &ctx.config, &url);
    }

    Ok((robots::NOINDEX, new_form(ctx, &event, AttendeeData::default(), FieldErrors::new())).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    Path(event_id): Path<i64>,
    Form(form): Form<AttendeeForm>,
) -> Result<Response, WebError> {
    let event = visible_event(&state, &ctx, event_id).await?;

    if attending(&state, &ctx, &event).await? {
        return already_attending(&ctx, &session, &event).await;
    }

    AttendEvent::new(&event, false, cf_core::time::today()).check()?;

    let event_url = domain_paths::event_url(&ctx.config, event.event_id);

    if ctx.current_user.is_none() {
        if !form.homepage.is_empty() {
            spam::EVENT_ATTENDEE.log_rejection("honeypot", ip);
            return Ok(Redirect::to(&event_url).into_response());
        }

        match spam::EVENT_ATTENDEE.check(&cookies, &ctx.config) {
            FormCheck::Valid => {}

            FormCheck::Expired => {
                let url = domain_paths::attendees_url(&ctx.config, event.event_id);
                spam::EVENT_ATTENDEE.start_at(&cookies, &ctx.config, &url);

                let mut errors = FieldErrors::new();
                errors.add("form", spam::EXPIRED_MESSAGE);

                let form = new_form(ctx, &event, form.into(), errors);
                return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
            }

            FormCheck::Rejected(reason) => {
                spam::EVENT_ATTENDEE.log_rejection(reason, ip);
                return Ok(Redirect::to(&event_url).into_response());
            }
        }
    }

    let data = AttendeeData::from(form);
    let mut conn = state.pool.acquire().await?;

    match events::create_attendee(&event, ctx.current_user.as_deref(), &data, &mut conn).await {
        Ok(_) => {}

        Err(CoreError::Validation(errors)) => {
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, new_form(ctx, &event, data, errors)).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session
        .insert("flash", "Sie haben sich erfolgreich angemeldet.")
        .await?;

    Ok(Redirect::to(&event_url).into_response())
}

async fn changeable_attendee(
    state: &AppState,
    ctx: &Ctx,
    event_id: i64,
    attendee_id: i64,
) -> Result<(Event, Attendee), WebError> {
    let event = visible_event(state, ctx, event_id).await?;
    let attendee = events::get_attendee(event.event_id, attendee_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    ChangeAttendee::new(ctx.actor(), &event, &attendee, cf_core::time::today()).check()?;

    Ok((event, attendee))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    _user: CurrentUser,
    ctx: Ctx,
    Path((event_id, attendee_id)): Path<(i64, i64)>,
) -> Result<Response, WebError> {
    let (event, attendee) = changeable_attendee(&state, &ctx, event_id, attendee_id).await?;
    let data = AttendeeData::from_attendee(&attendee);

    Ok(edit_form(ctx, &event, &attendee, data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    session: Session,
    Path((event_id, attendee_id)): Path<(i64, i64)>,
    Form(form): Form<AttendeeForm>,
) -> Result<Response, WebError> {
    let (event, attendee) = changeable_attendee(&state, &ctx, event_id, attendee_id).await?;
    let event_url = domain_paths::event_url(&ctx.config, event.event_id);
    let data = AttendeeData::from(form);
    let mut conn = state.pool.acquire().await?;

    match events::update_attendee(event.event_id, attendee.attendee_id, &data, user.user_id, &mut conn).await {
        Ok(Some(_)) => {}
        Ok(None) => return Err(WebError::NotFound),

        Err(CoreError::Validation(errors)) => {
            let form = edit_form(ctx, &event, &attendee, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    }

    session.insert("flash", "Ihre Anmeldung wurde geändert.").await?;

    Ok(Redirect::to(&event_url).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "events/confirm_delete.html.j2")]
struct ConfirmDeleteTpl {
    ctx: Ctx,
    title: String,
    attendee_name: String,
    event_name: String,
    action_url: String,
    cancel_url: String,
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    session: Session,
    Path((event_id, attendee_id)): Path<(i64, i64)>,
    Form(confirm): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    let (event, attendee) = changeable_attendee(&state, &ctx, event_id, attendee_id).await?;
    let event_url = domain_paths::event_url(&ctx.config, event.event_id);

    if !confirm.confirmed() {
        return Ok(ConfirmDeleteTpl {
            title: format!("Anmeldung von „{}“ löschen", attendee.name),
            action_url: domain_paths::delete_attendee_url(&ctx.config, event.event_id, attendee.attendee_id),
            cancel_url: event_url,
            attendee_name: attendee.name,
            event_name: event.name,
            ctx,
        }
        .into_response());
    }

    let mut conn = state.pool.acquire().await?;
    events::delete_attendee(event.event_id, attendee.attendee_id, user.user_id, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    session.insert("flash", "Die Anmeldung wurde gelöscht.").await?;

    Ok(Redirect::to(&event_url).into_response())
}
