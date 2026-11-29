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

use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use cf_core::time;
use cf_domains::page_cache::CachePolicy;
use cf_domains::{AppState, forums};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use jiff_sqlx::DateTime;
use sqlx::PgConnection;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::thread_queries::list_forum_ids;
use crate::views::stats::{self as views, Chart, PeriodView};
use crate::{helpers, page_cache};

const CACHE_TTL: Duration = Duration::from_secs(15 * 60);

struct Stats {
    intro: String,
    messages: i64,
    threads: i64,
    year: Option<Chart>,
    authors: Option<Chart>,
    four_years: Option<Chart>,
    overall: Option<Chart>,
    periods: Vec<PeriodView>,
}

#[derive(Template, WebTemplate)]
#[template(path = "stats/index.html.j2")]
struct StatsTpl {
    ctx: Ctx,
    title: String,
    stats: Option<Stats>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let forum_ids = list_forum_ids(&ctx);

    let stats = if forum_ids.is_empty() {
        None
    } else {
        let mut conn = state.pool.acquire().await?;
        Some(load(&ctx, &forum_ids, &mut conn).await?)
    };

    let title = match ctx.current_forum.as_deref() {
        Some(forum) => format!("Foren-Statistiken für das Forum „{}“", forum.name),
        None => "Foren-Statistiken für alle Foren".to_owned(),
    };

    let response = StatsTpl {
        ctx: ctx.clone(),
        title,
        stats,
    }
    .into_response();

    let policy = CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age: None,
    };

    Ok(page_cache::cacheable(&ctx, response, policy))
}

async fn load(ctx: &Ctx, forum_ids: &[i64], conn: &mut PgConnection) -> Result<Stats, WebError> {
    let today = time::today();
    let now: DateTime = Timestamp::now().to_zoned_datetime(TimeZone::UTC).datetime().into();
    let days_ago = |days: i64| time::utc_midnight(today.saturating_sub(days.days()));

    let last_week = today.saturating_sub(7.days());
    let periods = [
        ("stats-today", "Status heute".to_owned(), days_ago(0), days_ago(-1)),
        (
            "stats-last-week",
            format!("Status {} vor einer Woche", views::weekday(last_week.weekday())),
            days_ago(7),
            days_ago(6),
        ),
        ("stats-week", "Status der letzten sieben Tage".to_owned(), days_ago(7), now),
        ("stats-month", "Status der letzten dreißig Tage".to_owned(), days_ago(30), now),
        ("stats-year", "Status der letzten 360 Tage".to_owned(), days_ago(360), now),
    ];

    let mut period_views = Vec::with_capacity(periods.len());

    for (id, heading, from, to) in periods {
        let period = forums::period(forum_ids, from, to, &mut *conn).await?;

        period_views.push(PeriodView {
            id,
            heading,
            summary: views::summary(&period),
            period,
        });
    }

    let current = today.first_of_month();
    let last = current.saturating_sub(1.month());
    let year_start = current.saturating_sub(12.months());
    let four_years_start = current.saturating_sub(48.months());

    let totals = forums::monthly_totals(forum_ids, &mut *conn).await?;
    let authors =
        forums::monthly_authors(forum_ids, time::utc_midnight(year_start), time::utc_midnight(current), &mut *conn)
            .await?;
    let oldest = forums::oldest_forum_created(forum_ids, &mut *conn).await?;

    let overall_start = totals
        .first()
        .and_then(|t| Date::new(i16::try_from(t.year).ok()?, i8::try_from(t.month).ok()?, 1).ok())
        .unwrap_or(last);

    Ok(Stats {
        intro: views::intro(ctx.current_forum.as_deref().map(|f| f.name.as_str()), oldest.as_ref()),
        messages: totals.iter().map(|t| t.messages).sum(),
        threads: totals.iter().map(|t| t.threads).sum(),
        year: views::totals_chart("chart-year", &totals, year_start, last),
        authors: views::authors_chart("chart-authors", &authors, year_start, last),
        four_years: views::totals_chart("chart-four-years", &totals, four_years_start, last),
        overall: views::totals_chart("chart-overall", &totals, overall_start, last),
        periods: period_views,
    })
}
