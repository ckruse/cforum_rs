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
use axum::response::{IntoResponse, Response};
use cf_core::time;
use cf_domains::page_cache::CachePolicy;
use cf_domains::profiles::TagCount;
use cf_domains::reviews::forum::{TagRise, Totals};
use cf_domains::{AppState, forums, paths as domain_paths, reviews};
use cf_web_base::share::{self, SharePage, ShareQuery};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::views::review::{self as views, Change, CodeView, MessageLink, ReviewDecade, ReviewYear};
use crate::views::threads::ThreadListBuilder;
use crate::views::users::{self as user_views, Month};
use crate::{helpers, page_cache};

#[derive(Template, WebTemplate)]
#[template(path = "review/index.html.j2")]
pub struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    latest: Option<LatestYear>,
    decades: Vec<ReviewDecade>,
}

pub struct LatestYear {
    pub year: i16,
    pub count: String,
    pub url: String,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<impl IntoResponse, WebError> {
    let first = reviews::first_year(&state).await?.ok_or(WebError::NotFound)?;
    let forum_ids = reviews::public_forum_ids(&state);
    let totals = forums::monthly_totals(&forum_ids, &state.pool).await?;

    let mut years: Vec<ReviewYear> = (first..=reviews::latest_year(time::today()))
        .map(|year| ReviewYear {
            year,
            count: 0,
            url: domain_paths::review_year_url(&ctx.config, year),
            level: 1,
        })
        .collect();

    for month in &totals {
        let Ok(year) = i16::try_from(month.year) else {
            continue;
        };

        if let Some(entry) = years.iter_mut().find(|entry| entry.year == year) {
            entry.count += month.messages;
        }
    }

    let latest = years.last().map(|entry| LatestYear {
        year: entry.year,
        count: helpers::number(&entry.count),
        url: entry.url.clone(),
    });

    Ok(IndexTpl {
        title: "Jahresrückblicke",
        latest,
        decades: views::review_decades(years),
        ctx,
    })
}

pub struct Day {
    pub date: String,
    pub iso: String,
    pub count: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "review/show.html.j2")]
pub struct ShowTpl {
    ctx: Ctx,
    title: String,
    year: i16,
    totals: Totals,
    previous_year: i16,
    messages_change: Option<Change>,
    threads_change: Option<Change>,
    authors_change: Option<Change>,
    registrations_change: Option<Change>,
    months: Vec<Month>,
    chart_description: String,
    tags: Vec<TagCount>,
    rising: Vec<TagRise>,
    best: Vec<String>,
    longest_thread: Option<(String, MessageLink)>,
    busiest_day: Option<Day>,
    first_answer: Option<String>,
    unanswered: String,
    unanswered_percent: i64,
    first: Option<MessageLink>,
    last: Option<MessageLink>,
    code: Option<CodeView>,
    share_url: String,
    permalink: String,
}

async fn available_year(state: &AppState, year: &str) -> Result<i16, WebError> {
    let year = domain_paths::parse_year(year).ok_or(WebError::NotFound)?;
    let first = reviews::first_year(state).await?.ok_or(WebError::NotFound)?;

    if !reviews::available(year, first, time::today()) {
        return Err(WebError::NotFound);
    }

    Ok(year)
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, Path(year): Path<String>) -> Result<Response, WebError> {
    let year = available_year(&state, &year).await?;
    let review = reviews::store::forum_review(&state, year)
        .await?
        .ok_or(WebError::NotFound)?;

    let previous_year = year - 1;
    let totals = review.totals;
    let previous = review.previous;
    let months = user_views::months_between(&review.months, (i32::from(year), 1), (i32::from(year), 12));
    let permalink = domain_paths::review_year_url(&ctx.config, year);
    let builder = ThreadListBuilder::new(&ctx, &permalink);

    let tpl = ShowTpl {
        title: format!("Das Forumsjahr {year}"),
        year,
        totals,
        previous_year,
        messages_change: views::change(totals.messages, previous.messages, previous_year),
        threads_change: views::change(totals.threads, previous.threads, previous_year),
        authors_change: views::change(totals.authors, previous.authors, previous_year),
        registrations_change: views::change(totals.registrations, previous.registrations, previous_year),
        chart_description: user_views::chart_description(&months),
        months,
        tags: review.tags.clone(),
        rising: review.rising.clone(),
        best: user_views::message_headers(&builder, &review.best, "best-", 3),
        longest_thread: review
            .longest_thread
            .as_ref()
            .map(|(count, entry)| (helpers::number(count), views::message_link(&ctx, entry))),
        busiest_day: review.busiest_day.map(|(date, count)| Day {
            date: views::long_date(date),
            iso: views::iso_date(date),
            count: helpers::number(&count),
        }),
        first_answer: review.median_first_answer.map(views::duration),
        unanswered: helpers::number(&review.unanswered),
        unanswered_percent: views::percent(review.unanswered, totals.threads),
        first: review.first.as_ref().map(|entry| views::message_link(&ctx, entry)),
        last: review.last.as_ref().map(|entry| views::message_link(&ctx, entry)),
        code: views::code(&review.code),
        share_url: domain_paths::review_share_url(&ctx.config, year),
        permalink,
        ctx: ctx.clone(),
    };

    let ttl = if year < time::today().year() {
        page_cache::ARCHIVED_TTL
    } else {
        page_cache::DEFAULT_TTL
    };

    Ok(page_cache::cacheable(
        &ctx,
        tpl.into_response(),
        CachePolicy {
            ttl: Some(ttl),
            max_age: None,
        },
    ))
}

#[debug_handler]
pub async fn share(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(year): Path<String>,
    Query(query): Query<ShareQuery>,
) -> Result<Response, WebError> {
    let year = available_year(&state, &year).await?;

    let page = SharePage {
        title: format!("Jahresrückblick {year} teilen"),
        subject: format!("Das Forumsjahr {year} im SELFHTML-Forum"),
        permalink: domain_paths::review_year_url(&ctx.config, year),
        share_url: domain_paths::review_share_url(&ctx.config, year),
        back_url: domain_paths::review_year_url(&ctx.config, year),
        back_label: "zurück zum Jahresrückblick",
    };

    share::render(&ctx, page, query)
}
