use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Json, debug_handler};
use cf_domains::AppState;
use cf_domains::messages::votes::{self, VoteResult, VoteType};
use cf_web_base::form::Form;
use tower_sessions::Session;

use super::utils::{AcceptTarget, DownvoteTarget, MessageTarget, UpvoteTarget};
use crate::error::WebError;
use crate::helpers;
use crate::middlewares::auth::CurrentUser;
use crate::return_url::ReturnTo;
use crate::views::message::voting_result;

#[debug_handler(state = AppState)]
pub async fn upvote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: UpvoteTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    let (result, effects) =
        votes::vote(target.message_ref(), user.user_id, VoteType::Up, &target.ctx.settings, &mut conn).await?;

    effects.apply(&state).await;

    let message = vote_message(result);
    voting_response(&state, &session, &headers, &target, user.user_id, message, params.return_to.as_deref()).await
}

#[debug_handler(state = AppState)]
pub async fn downvote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    session: Session,
    headers: HeaderMap,
    target: DownvoteTarget,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    let (result, effects) =
        votes::vote(target.message_ref(), user.user_id, VoteType::Down, &target.ctx.settings, &mut conn).await?;

    effects.apply(&state).await;

    let message = vote_message(result);
    voting_response(&state, &session, &headers, &target, user.user_id, message, params.return_to.as_deref()).await
}

fn vote_message(result: VoteResult) -> &'static str {
    match result {
        VoteResult::Cast => "Die Bewertung wurde gespeichert.",
        VoteResult::Withdrawn => "Die Bewertung wurde zurückgenommen.",
    }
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
