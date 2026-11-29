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
use axum::response::IntoResponse;
use cf_domains::{AppState, advent};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::views::advent::{self as views, CalendarDay, DayKind};

#[derive(Debug, Template, WebTemplate)]
#[template(path = "advent/index.html.j2")]
pub struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    years: Vec<i16>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<impl IntoResponse, WebError> {
    let years = advent::list_years(&state.pool).await?;

    Ok(IndexTpl {
        ctx,
        title: "Adventskalender",
        years,
    })
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "advent/show.html.j2")]
pub struct ShowTpl {
    ctx: Ctx,
    title: String,
    year: i16,
    days: Vec<CalendarDay>,
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(year): Path<String>,
) -> Result<impl IntoResponse, WebError> {
    let year = parse_year(&year).ok_or(WebError::NotFound)?;
    let days = advent::list_days(year as i32, &state.pool).await?;

    if days.is_empty() {
        return Err(WebError::NotFound);
    }

    let days = views::calendar(&views::markdown(&ctx), year, &days, cf_core::time::today());

    Ok(ShowTpl {
        ctx,
        title: format!("Adventskalender {year}"),
        year,
        days,
    })
}

fn parse_year(value: &str) -> Option<i16> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let year: i16 = value.parse().ok()?;

    if (1..=9999).contains(&year) { Some(year) } else { None }
}
