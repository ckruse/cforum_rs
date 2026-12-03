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
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::advent::{self, Day, DayData, DayRecord};
use cf_domains::{AppState, media, paths as domain_paths};
use cf_web_base::form::Form;
use jiff::civil::Date;
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::ConfirmInput;
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::views::admin::AdminSubnav;
use crate::views::advent::{self as views, CalendarDay, DayKind};

fn advent_subnav(ctx: &Ctx) -> AdminSubnav {
    AdminSubnav::new(ctx)
        .with_action("Neuer Adventskalender-Tag", domain_paths::admin_new_advent_day_url(&ctx.config, None))
}

fn edit_url(ctx: &Ctx, year: i16, day_id: i64) -> String {
    domain_paths::admin_edit_advent_day_url(&ctx.config, &year.to_string(), day_id)
}

fn year_redirect(ctx: &Ctx, day: &Day) -> Response {
    Redirect::to(&domain_paths::admin_advent_year_url(&ctx.config, day.date.to_jiff().year())).into_response()
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/advent/years.html.j2")]
struct IndexYearsTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    years: Vec<i16>,
}

impl IndexYearsTpl {
    fn year_url(&self, year: &i16) -> String {
        domain_paths::admin_advent_year_url(&self.ctx.config, *year)
    }
}

#[debug_handler]
pub async fn index_years(State(state): State<AppState>, ctx: Ctx, _: Admin) -> Result<impl IntoResponse, WebError> {
    let years = advent::list_years(&state.pool).await?;

    Ok(IndexYearsTpl {
        title: "Adventskalender verwalten",
        subnav: advent_subnav(&ctx),
        years,
        ctx,
    })
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/advent/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    year: i16,
    days: Vec<CalendarDay>,
}

impl IndexTpl {
    fn edit_url(&self, day_id: &i64) -> String {
        edit_url(&self.ctx, self.year, *day_id)
    }

    fn delete_url(&self, day_id: &i64) -> String {
        domain_paths::admin_delete_advent_day_url(&self.ctx.config, self.year, *day_id)
    }

    fn new_url(&self, no: &i8) -> String {
        domain_paths::admin_new_advent_day_url(&self.ctx.config, Date::new(self.year, 12, *no).ok())
    }
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(year): Path<i16>,
) -> Result<impl IntoResponse, WebError> {
    let days = advent::list_days(year.into(), &state.pool).await?;
    let days = views::calendar(&views::markdown(&ctx), year, &days, Date::MAX);

    if days.is_empty() {
        return Err(WebError::NotFound);
    }

    Ok(IndexTpl {
        title: format!("Adventskalender {year} verwalten"),
        subnav: advent_subnav(&ctx),
        year,
        days,
        ctx,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct DayForm {
    #[serde(default)]
    date: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    link: String,
    #[serde(default)]
    content: String,
}

impl From<DayForm> for DayData {
    fn from(form: DayForm) -> Self {
        Self {
            date: form.date,
            user: form.user,
            author: form.author,
            subject: form.subject,
            link: form.link,
            content: form.content,
        }
    }
}

const FIELDS: [(&str, &str); 6] = [
    ("date", "Datum"),
    ("user", "Autor (Benutzer)"),
    ("author", "Autor (Name)"),
    ("subject", "Betreff"),
    ("link", "Link"),
    ("content", "Inhalt"),
];

#[derive(Template, WebTemplate)]
#[template(path = "admin/advent/form.html.j2")]
struct FormTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    day: Option<DayRecord>,
    action: String,
    cancel_url: String,
    data: DayData,
    max_length: i64,
    upload_max: i64,
    errors: FieldErrors,
}

impl FormTpl {
    fn new(ctx: Ctx, day: Option<DayRecord>, data: DayData, errors: FieldErrors) -> Self {
        let (title, action, cancel_url) = match &day {
            Some(day) => {
                let year = day.date.to_jiff().year();

                (
                    format!("Adventskalender-Tag „{}“ bearbeiten", day.subject),
                    edit_url(&ctx, year, day.id),
                    domain_paths::admin_advent_year_url(&ctx.config, year),
                )
            }

            None => (
                "Neuer Adventskalender-Tag".to_owned(),
                domain_paths::admin_advent_url(&ctx.config),
                domain_paths::admin_advent_url(&ctx.config),
            ),
        };

        Self {
            title,
            subnav: advent_subnav(&ctx),
            action,
            cancel_url,
            max_length: ctx.settings.max_message_length.unwrap_or_default(),
            upload_max: media::max_upload_bytes(&ctx.settings),
            day,
            data,
            errors,
            ctx,
        }
    }

    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        format!("advent_day_{name}")
    }

    fn error_fields(&self) -> Vec<(&'static str, &'static str)> {
        FIELDS
            .into_iter()
            .filter(|(name, _)| !self.errors.get(name).is_empty())
            .collect()
    }

    fn delete_url(&self, day: &DayRecord) -> String {
        domain_paths::admin_delete_advent_day_url(&self.ctx.config, day.date.to_jiff().year(), day.id)
    }
}

async fn load_day(state: &AppState, year: i16, day_id: i64) -> Result<DayRecord, WebError> {
    advent::get_day(day_id, &state.pool)
        .await?
        .filter(|day| day.date.to_jiff().year() == year)
        .ok_or(WebError::NotFound)
}

#[derive(Debug, Default, Deserialize)]
pub struct NewParams {
    #[serde(default)]
    date: String,
}

#[debug_handler]
pub async fn new(ctx: Ctx, _: Admin, Query(params): Query<NewParams>) -> Result<Response, WebError> {
    let data = DayData {
        date: params.date,
        user: String::new(),
        author: String::new(),
        subject: String::new(),
        link: String::new(),
        content: String::new(),
    };

    Ok(FormTpl::new(ctx, None, data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Form(form): Form<DayForm>,
) -> Result<Response, WebError> {
    let data = DayData::from(form);
    let mut conn = state.pool.acquire().await?;

    let (day, effects) = match advent::create_day(&data, admin.user_id, &mut conn).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, None, data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Der Adventskalender-Tag „{}“ wurde angelegt.", day.subject))
        .await?;

    Ok(year_redirect(&ctx, &day))
}

#[debug_handler]
pub async fn edit(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path((year, day_id)): Path<(i16, i64)>,
) -> Result<Response, WebError> {
    let day = load_day(&state, year, day_id).await?;
    let data = DayData::from_record(&day);

    Ok(FormTpl::new(ctx, Some(day), data, FieldErrors::new()).into_response())
}

#[debug_handler]
pub async fn update(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path((year, day_id)): Path<(i16, i64)>,
    Form(form): Form<DayForm>,
) -> Result<Response, WebError> {
    let day = load_day(&state, year, day_id).await?;
    let data = DayData::from(form);
    let mut conn = state.pool.acquire().await?;

    let (updated, effects) = match advent::update_day(day.id, &data, admin.user_id, &mut conn).await {
        Ok(Some(updated)) => updated,
        Ok(None) => return Err(WebError::NotFound),

        Err(CoreError::Validation(errors)) => {
            let page = FormTpl::new(ctx, Some(day), data, errors);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Der Adventskalender-Tag „{}“ wurde gespeichert.", updated.subject))
        .await?;

    Ok(year_redirect(&ctx, &updated))
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/advent/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    day: DayRecord,
}

impl DeleteTpl {
    fn date_label(&self) -> String {
        let date = self.day.date.to_jiff();
        format!("{}. Dezember {}", date.day(), date.year())
    }

    fn delete_url(&self) -> String {
        domain_paths::admin_delete_advent_day_url(&self.ctx.config, self.day.date.to_jiff().year(), self.day.id)
    }

    fn edit_url(&self) -> String {
        edit_url(&self.ctx, self.day.date.to_jiff().year(), self.day.id)
    }
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path((year, day_id)): Path<(i16, i64)>,
    Form(input): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    let day = load_day(&state, year, day_id).await?;

    if !input.confirmed() {
        return Ok(DeleteTpl {
            title: format!("Adventskalender-Tag „{}“ löschen", day.subject),
            subnav: advent_subnav(&ctx),
            day,
            ctx,
        }
        .into_response());
    }

    let mut conn = state.pool.acquire().await?;

    let Some((deleted, effects)) = advent::delete_day(day.id, admin.user_id, &mut conn).await? else {
        return Err(WebError::NotFound);
    };

    effects.apply(&state).await;

    session
        .insert("flash", format!("Der Adventskalender-Tag „{}“ wurde gelöscht.", deleted.subject))
        .await?;

    Ok(year_redirect(&ctx, &deleted))
}
