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
use cf_domains::accounts::{self, MastodonAccount, User};
use cf_domains::messages::MessageWithThread;
use cf_domains::profiles::{self, Column, ListedUser, ScorePage, TagCount, UserBadge};
use cf_domains::{AppState, paths as domain_paths, reviews, settings, tags};
use serde::Deserialize;
use sqlx::PgConnection;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::context::Ctx;
use crate::thread_queries::visibility;
use crate::view_options::ViewOptions;
use crate::views::review::{self as review_views, ReviewDecade, ReviewYear};
use crate::views::threads::ThreadListBuilder;
use crate::views::users::{self as views, Month, ScoreRow, SortHeader};
use crate::{paths, robots};

pub mod avatar;
pub mod deletion;
pub mod export;
pub mod passwords;
pub mod profile;
pub mod register;
pub mod review;

const USERS_PER_PAGE: i64 = 50;
const PER_PAGE: i64 = 50;
const TAG_COUNTS: i64 = 10;
const NEWEST_MESSAGES: i64 = 5;
const BEST_SCORED_MESSAGES: i64 = 10;
const RECEIVED_SCORES: i64 = 10;

#[derive(Debug, Default, Deserialize)]
pub struct IndexParams {
    #[serde(default)]
    s: String,
    #[serde(default)]
    sort: Column,
    #[serde(default)]
    dir: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "users/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    term: String,
    headers: Vec<SortHeader>,
    users: Vec<ListedUser>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Query(params): Query<IndexParams>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let term = params.s.trim().to_owned();
    let descending = params.dir == "desc";

    let mut conn = state.pool.acquire().await?;

    let search = if term.is_empty() { None } else { Some(term.as_str()) };
    let users = profiles::list_users(search, params.sort, descending, page, USERS_PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let dir = if descending { "desc" } else { "asc" };
    let page_links = helpers::pagination(
        page,
        users.pages,
        &domain_paths::users_url(&ctx.config),
        &ctx.url_flags,
        &[("s", search), ("sort", Some(params.sort.as_str())), ("dir", Some(dir))],
    );

    Ok((
        robots::NOINDEX,
        IndexTpl {
            title: "Benutzer",
            headers: views::sort_headers(&ctx, &term, params.sort, descending),
            users: users.users,
            page_links,
            term,
            ctx,
        },
    ))
}

struct Personal {
    jabber_id: Option<String>,
    twitter_handle: Option<String>,
    mastodon: Option<MastodonAccount>,
    url: Option<String>,
    url_linkable: bool,
    description: Option<String>,
}

#[derive(Template, WebTemplate)]
#[template(path = "users/show.html.j2")]
struct ShowTpl {
    ctx: Ctx,
    title: String,
    user: User,
    avatar: Option<String>,
    own: bool,
    messages_count: i64,
    personal: Option<Personal>,
    personal_hidden_note: bool,
    public_after_days: i64,
    tag_counts: Vec<TagCount>,
    months: Vec<Month>,
    review_decades: Vec<ReviewDecade>,
    chart_description: String,
    newest: Vec<String>,
    best: Vec<String>,
    scores_heading: &'static str,
    scores: Vec<ScoreRow>,
    badges: Vec<UserBadge>,
    can_edit: bool,
    can_mail: bool,
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, Path(user_id): Path<i64>) -> Result<Response, WebError> {
    let user = profile_user(&state, &ctx, user_id).await?;
    let own = ctx.current_user.as_ref().is_some_and(|u| u.user_id == user.user_id);
    let vis = visibility(&ctx);

    let (personal_public, messages_count, tag_counts, month_counts, badges, user_settings, first_year) = tokio::try_join!(
        profiles::personal_data_public(user.user_id, &state.pool),
        profiles::count_messages(user.user_id, &vis, None, &state.pool),
        profiles::tag_counts(user.user_id, &vis, None, TAG_COUNTS, &state.pool),
        profiles::messages_per_month(user.user_id, &vis, &state.pool),
        profiles::user_badges(user.user_id, &state.pool),
        settings::load_user_settings(user.user_id, &state.pool),
        reviews::first_year(&state),
    )?;

    let mut conn = state.pool.acquire().await?;

    let mut newest = profiles::list_messages(user.user_id, &vis, 1, NEWEST_MESSAGES, &mut conn)
        .await?
        .map(|page| page.messages)
        .unwrap_or_default();
    let mut best = profiles::best_scored_messages(user.user_id, &vis, None, BEST_SCORED_MESSAGES, &mut conn).await?;
    let mut scores = profiles::received_scores(user.user_id, &vis, own, 1, RECEIVED_SCORES, &mut conn)
        .await?
        .map(|page| page.entries)
        .unwrap_or_default();

    let entries = newest
        .iter_mut()
        .chain(best.iter_mut())
        .chain(scores.iter_mut().filter_map(|score| score.message.as_mut()))
        .collect();
    attach_tags(entries, &mut conn).await?;

    let show_personal = messages_count > 0 && (personal_public || own || ctx.can_moderate);
    let personal = if show_personal {
        let options = user_settings.map(|s| s.options.0).unwrap_or_default();
        let url = present(options.url);

        Some(Personal {
            jabber_id: present(options.jabber_id),
            twitter_handle: present(options.twitter_handle),
            mastodon: options.mastodon.as_deref().and_then(accounts::parse_mastodon),
            url_linkable: url.as_deref().and_then(helpers::web_url).is_some(),
            url,
            description: options
                .description
                .and_then(|text| views::description_html(&ctx, user.user_id, &text)),
        })
    } else {
        None
    };

    let return_to = paths::user_url(&ctx, user.user_id);
    let builder = ThreadListBuilder::new(&ctx, &return_to);
    let months = views::months(&month_counts);
    let today = cf_core::time::today();
    let mut review_years: Vec<ReviewYear> = Vec::new();

    for month in &month_counts {
        let Ok(year) = i16::try_from(month.year) else {
            continue;
        };

        if !first_year.is_some_and(|first| reviews::available(year, first, today)) {
            continue;
        }

        match review_years.last_mut() {
            Some(last) if last.year == year => last.count += month.count,
            _ => review_years.push(ReviewYear {
                year,
                count: month.count,
                url: paths::user_review_url(&ctx, user.user_id, year),
                level: 1,
            }),
        }
    }

    let review_decades = review_views::review_decades(review_years);

    let tpl = ShowTpl {
        title: format!("Benutzer {}", user.username),
        avatar: domain_paths::medium_avatar_url(&ctx.config, Some(&user)),
        own,
        messages_count,
        personal,
        personal_hidden_note: own && messages_count > 0 && !personal_public,
        public_after_days: profiles::PUBLIC_AFTER_DAYS,
        tag_counts,
        chart_description: views::chart_description(&months),
        months,
        review_decades,
        newest: views::message_headers(&builder, &newest, "neu-", 3),
        best: views::message_headers(&builder, &best, "best-", 3),
        scores_heading: if own {
            "Bewertungsverlauf"
        } else {
            "erhaltene Bewertungen"
        },
        scores: views::score_rows(&builder, &scores),
        badges,
        can_edit: own || ctx.is_admin(),
        can_mail: ctx.current_user.is_some() && !own,
        user,
        ctx: ctx.clone(),
    };

    Ok(tpl.into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "users/messages.html.j2")]
struct MessagesTpl {
    ctx: Ctx,
    title: String,
    headers: Vec<String>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn messages(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path(user_id): Path<i64>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let user = profile_user(&state, &ctx, user_id).await?;
    let mut conn = state.pool.acquire().await?;

    let mut messages = profiles::list_messages(user.user_id, &visibility(&ctx), page, PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    attach_tags(messages.messages.iter_mut().collect(), &mut conn).await?;

    let base_url = domain_paths::user_messages_url(&ctx.config, user.user_id);
    let current_url = helpers::page_url(&base_url, &ctx.url_flags, &[], page);
    let builder = ThreadListBuilder::new(&ctx, &current_url);

    Ok(MessagesTpl {
        title: format!("alle Beiträge von Benutzer „{}“", user.username),
        headers: views::message_headers(&builder, &messages.messages, "", 2),
        page_links: helpers::pagination(page, messages.pages, &base_url, &ctx.url_flags, &[]),
        ctx: ctx.clone(),
    })
}

#[derive(Template, WebTemplate)]
#[template(path = "users/scores.html.j2")]
struct ScoresTpl {
    ctx: Ctx,
    title: String,
    empty: &'static str,
    rows: Vec<ScoreRow>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn scores(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path(user_id): Path<i64>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let user = profile_user(&state, &ctx, user_id).await?;
    let own = ctx.current_user.as_ref().is_some_and(|u| u.user_id == user.user_id);
    let mut conn = state.pool.acquire().await?;

    let scores = profiles::received_scores(user.user_id, &visibility(&ctx), own, page, PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    score_list(
        &ctx,
        scores,
        page,
        &domain_paths::user_scores_url(&ctx.config, user.user_id),
        format!("alle Punkte von Benutzer „{}“", user.username),
        "bisher keine Punkte",
        &mut conn,
    )
    .await
}

#[debug_handler]
pub async fn votes(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path(user_id): Path<i64>,
) -> Result<impl IntoResponse, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let user = profile_user(&state, &ctx, user_id).await?;

    if ctx.current_user.as_ref().is_none_or(|u| u.user_id != user.user_id) {
        return Err(WebError::Forbidden);
    }

    let mut conn = state.pool.acquire().await?;

    let votes = profiles::own_votes(user.user_id, &visibility(&ctx), page, PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    score_list(
        &ctx,
        votes,
        page,
        &domain_paths::user_votes_url(&ctx.config, user.user_id),
        format!("alle Bewertungen von Benutzer „{}“", user.username),
        "bisher keine Bewertungen",
        &mut conn,
    )
    .await
}

async fn score_list(
    ctx: &Ctx,
    mut scores: ScorePage,
    page: i64,
    base_url: &str,
    title: String,
    empty: &'static str,
    conn: &mut PgConnection,
) -> Result<Response, WebError> {
    attach_tags(
        scores
            .entries
            .iter_mut()
            .filter_map(|entry| entry.message.as_mut())
            .collect(),
        conn,
    )
    .await?;

    let current_url = helpers::page_url(base_url, &ctx.url_flags, &[], page);
    let builder = ThreadListBuilder::new(ctx, &current_url);

    Ok((
        robots::NOINDEX,
        ScoresTpl {
            title,
            empty,
            rows: views::score_list_rows(&builder, &scores.entries),
            page_links: helpers::pagination(page, scores.pages, base_url, &ctx.url_flags, &[]),
            ctx: ctx.clone(),
        },
    )
        .into_response())
}

async fn profile_user(state: &AppState, ctx: &Ctx, user_id: i64) -> Result<User, WebError> {
    let user = profiles::get_profile_user(user_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    if !public_profile(&user) && !ctx.is_admin() {
        return Err(WebError::NotFound);
    }

    Ok(user)
}

async fn attach_tags(entries: Vec<&mut MessageWithThread>, conn: &mut PgConnection) -> Result<(), WebError> {
    let message_ids = entries.iter().map(|entry| entry.message.message_id).collect::<Vec<_>>();
    let message_tags = tags::list_for_messages(&message_ids, &mut *conn).await?;

    for entry in entries {
        entry.message.tags = message_tags.get(&entry.message.message_id).cloned().unwrap_or_default();
    }

    Ok(())
}

fn public_profile(user: &User) -> bool {
    user.is_active() && user.is_confirmed()
}

fn present(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

async fn editable_user(state: &AppState, ctx: &Ctx, user_id: i64) -> Result<(User, bool), WebError> {
    let own = ctx.current_user.as_ref().is_some_and(|u| u.user_id == user_id);

    if !own && !ctx.is_admin() {
        return Err(WebError::Forbidden);
    }

    let user = profiles::get_profile_user(user_id, &state.pool)
        .await?
        .filter(|user| !user.in_deletion)
        .ok_or(WebError::NotFound)?;

    Ok((user, own))
}
