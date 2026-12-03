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

use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Json, debug_handler};
use cf_domains::AppState;
use cf_domains::messages::votes::{self, VoteType};
use cf_web_base::form::Form;
use cf_web_base::message_targets::{AcceptTarget, DownvoteTarget, MessageTarget, UpvoteTarget};
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers;
use crate::middlewares::auth::CurrentUser;
use crate::return_url::ReturnTo;
use crate::views::message::voting_result;

#[derive(Debug, Deserialize)]
pub struct VoteForm {
    #[serde(default)]
    return_to: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    withdraw: bool,
}

#[debug_handler(state = AppState)]
pub async fn upvote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: UpvoteTarget,
    Form(form): Form<VoteForm>,
) -> Result<Response, WebError> {
    let message = change_vote(&state, &target, user.user_id, VoteType::Up, form.withdraw).await?;
    voting_response(&state, &session, &headers, &target, user.user_id, message, form.return_to.as_deref()).await
}

#[debug_handler(state = AppState)]
pub async fn downvote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: DownvoteTarget,
    Form(form): Form<VoteForm>,
) -> Result<Response, WebError> {
    let message = change_vote(&state, &target, user.user_id, VoteType::Down, form.withdraw).await?;
    voting_response(&state, &session, &headers, &target, user.user_id, message, form.return_to.as_deref()).await
}

async fn change_vote<C>(
    state: &AppState,
    target: &MessageTarget<C>,
    user_id: i64,
    vote_type: VoteType,
    withdraw: bool,
) -> Result<&'static str, WebError> {
    let mut conn = state.pool.acquire().await?;

    if withdraw {
        votes::withdraw(target.message_ref(), user_id, vote_type, &mut conn)
            .await?
            .apply(state)
            .await;

        return Ok("Die Bewertung wurde zurückgenommen.");
    }

    votes::vote(target.message_ref(), user_id, vote_type, &target.ctx.settings, &mut conn)
        .await?
        .apply(state)
        .await;

    Ok("Die Bewertung wurde gespeichert.")
}

#[debug_handler(state = AppState)]
pub async fn accept(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: AcceptTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    votes::accept(target.message_ref(), user.user_id, &target.ctx.settings, &mut conn)
        .await?
        .apply(&state)
        .await;

    voting_response(
        &state,
        &session,
        &headers,
        &target,
        user.user_id,
        "Die Antwort wurde als Lösung akzeptiert.",
        params.return_to.as_deref(),
    )
    .await
}

#[debug_handler(state = AppState)]
pub async fn unaccept(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: AcceptTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    votes::unaccept(target.message_ref(), user.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    voting_response(
        &state,
        &session,
        &headers,
        &target,
        user.user_id,
        "Die Antwort ist nicht länger als Lösung akzeptiert.",
        params.return_to.as_deref(),
    )
    .await
}

async fn voting_response<C>(
    state: &AppState,
    session: &Session,
    headers: &HeaderMap,
    target: &MessageTarget<C>,
    user_id: i64,
    message: &'static str,
    return_to: Option<&str>,
) -> Result<Response, WebError> {
    let vote_state = votes::vote_state(target.mid, user_id, &state.pool).await?;

    if !helpers::wants_json(headers) {
        session.insert("flash", message).await?;
        return Ok(Redirect::to(&target.back_url(headers, return_to)).into_response());
    }

    let accept_url = target.action_url(if vote_state.accepted { "unaccept" } else { "accept" });

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(voting_result(&vote_state, accept_url, message)))
        .into_response())
}
