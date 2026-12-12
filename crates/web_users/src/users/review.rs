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
use cf_domains::accounts::User;
use cf_domains::profiles::{TagCount, UserBadge};
use cf_domains::reviews::user::{Partner, UserReview};
use cf_domains::{AppState, paths as domain_paths, reviews};
use cf_web_base::share::{self, SharePage, ShareQuery};

use super::profile_user;
use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::thread_queries::visibility;
use crate::views::review::{self as views, ArchetypeView, CodeView, Hour, MessageLink};
use crate::views::threads::ThreadListBuilder;
use crate::views::users::{self as user_views, Month};
use crate::{helpers, paths, robots};

pub struct Span {
    pub days: String,
    pub from: String,
    pub from_iso: String,
    pub until: String,
    pub until_iso: String,
}

pub struct Day {
    pub date: String,
    pub iso: String,
    pub count: String,
}

pub struct Hours {
    pub rows: Vec<Hour>,
    pub summary: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "users/review.html.j2")]
pub struct ShowTpl {
    ctx: Ctx,
    title: String,
    user: User,
    year: i16,
    messages: i64,
    threads: i64,
    answers: i64,
    delta: Option<String>,
    months: Vec<Month>,
    chart_description: String,
    archetype: ArchetypeView,
    tags: Vec<TagCount>,
    new_tags: Vec<TagCount>,
    best: Vec<String>,
    accepted: i64,
    points: i64,
    badges: Vec<UserBadge>,
    mentions: i64,
    replied_to: Vec<Partner>,
    replied_by: Vec<Partner>,
    streak: Option<Span>,
    record_day: Option<Day>,
    fastest: Option<(String, MessageLink)>,
    longest: Option<(String, MessageLink)>,
    code: Option<CodeView>,
    hours: Option<Hours>,
    percentile: Option<i64>,
    yield_facts: usize,
    share_url: String,
    permalink: String,
}

async fn load(state: &AppState, ctx: &Ctx, user_id: i64, year: &str) -> Result<(User, i16, bool), WebError> {
    let user = profile_user(state, ctx, user_id).await?;
    let year = domain_paths::parse_year(year).ok_or(WebError::NotFound)?;
    let first = reviews::first_year(state).await?.ok_or(WebError::NotFound)?;

    if !reviews::available(year, first, time::today()) {
        return Err(WebError::NotFound);
    }

    let own = ctx.current_user.as_ref().is_some_and(|u| u.user_id == user.user_id);

    Ok((user, year, own))
}

fn title(user: &User, year: i16, own: bool) -> String {
    if own {
        format!("Ihr Forumsjahr {year}")
    } else {
        format!("Das Forumsjahr {year} von {}", user.username)
    }
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    Path((user_id, year)): Path<(i64, String)>,
) -> Result<Response, WebError> {
    let (user, year, own) = load(&state, &ctx, user_id, &year).await?;
    let vis = visibility(&ctx);
    let mut conn = state.pool.acquire().await?;

    let review = reviews::store::user_review(user.user_id, year, &vis, own, &state.config.base_url, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let tpl = template(&ctx, user, own, review);

    Ok((robots::NOINDEX, tpl).into_response())
}

fn template(ctx: &Ctx, user: User, own: bool, review: UserReview) -> ShowTpl {
    let year = review.year;
    let months = user_views::months_between(&review.months, (i32::from(year), 1), (i32::from(year), 12));
    let records = review.records;
    let permalink = domain_paths::user_review_url(&ctx.config, user.user_id, year);
    let builder = ThreadListBuilder::new(ctx, &permalink);
    let yield_facts = [review.accepted, review.points, review.mentions]
        .iter()
        .filter(|value| **value > 0)
        .count()
        + usize::from(review.percentile.is_some());

    ShowTpl {
        title: title(&user, year, own),
        year,
        messages: review.messages,
        threads: review.threads,
        answers: review.answers,
        delta: views::delta(review.messages, review.previous, year - 1),
        chart_description: user_views::chart_description(&months),
        months,
        archetype: views::archetype(review.archetype),
        tags: review.tags,
        new_tags: review.new_tags,
        best: user_views::message_headers(&builder, &review.best, "best-", 3),
        accepted: review.accepted,
        points: review.points,
        badges: review.badges,
        mentions: review.mentions,
        replied_to: review.replied_to,
        replied_by: review.replied_by,
        streak: records.streak.filter(|streak| streak.days > 1).map(|streak| Span {
            days: helpers::number(&streak.days),
            from: views::long_date(streak.from),
            from_iso: views::iso_date(streak.from),
            until: views::long_date(streak.until),
            until_iso: views::iso_date(streak.until),
        }),
        record_day: records.record_day.map(|(date, count)| Day {
            date: views::long_date(date),
            iso: views::iso_date(date),
            count: helpers::number(&count),
        }),
        fastest: records
            .fastest
            .map(|(seconds, entry)| (views::duration(seconds), views::message_link(ctx, &entry))),
        longest: records
            .longest
            .map(|(chars, entry)| (helpers::number(&chars), views::message_link(ctx, &entry))),
        code: views::code(&review.code),
        hours: review.hours.map(|hours| Hours {
            rows: views::hours(&hours),
            summary: views::hours_summary(&hours),
        }),
        percentile: review.percentile,
        yield_facts,
        share_url: domain_paths::user_review_share_url(&ctx.config, user.user_id, year),
        permalink,
        user,
        ctx: ctx.clone(),
    }
}

#[debug_handler]
pub async fn share(
    State(state): State<AppState>,
    ctx: Ctx,
    Path((user_id, year)): Path<(i64, String)>,
    Query(query): Query<ShareQuery>,
) -> Result<Response, WebError> {
    let (user, year, own) = load(&state, &ctx, user_id, &year).await?;
    let permalink = domain_paths::user_review_url(&ctx.config, user.user_id, year);

    let page = SharePage {
        title: format!("{} teilen", title(&user, year, own)),
        subject: format!("Das Forumsjahr {year} von {} im SELFHTML-Forum", user.username),
        share_url: domain_paths::user_review_share_url(&ctx.config, user.user_id, year),
        back_url: permalink.clone(),
        back_label: "zurück zum Jahresrückblick",
        permalink,
    };

    share::render(&ctx, page, query)
}
