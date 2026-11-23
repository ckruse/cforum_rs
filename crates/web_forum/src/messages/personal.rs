use axum::debug_handler;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::effects::Effects;
use cf_domains::notifications::{self, MESSAGE_NOTIFICATION_TYPES};
use cf_domains::{AppState, messages};
use cf_web_base::form::Form;

use super::utils::{MessageAction, RemoveAction};
use crate::error::WebError;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::return_url::{ReturnTo, return_url};
use crate::thread_queries::list_forum_ids;
use crate::{helpers, paths};

#[debug_handler(state = AppState)]
pub async fn subscribe(action: MessageAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::subscribe(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht wurde erfolgreich abonniert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unsubscribe(action: RemoveAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::unsubscribe(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht wurde erfolgreich deabonniert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn interesting(action: MessageAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::mark_interesting(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht wurde erfolgreich als interessant markiert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn boring(action: RemoveAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    messages::unmark_interesting(action.user_id, action.mid, &action.pool).await?;

    action
        .redirect("Die Nachricht ist nicht länger als interessant markiert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unread(
    State(state): State<AppState>,
    action: MessageAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    if action.thread.archived {
        return Err(WebError::Forbidden);
    }

    messages::mark_message_unread(action.mid, action.user_id, &action.pool).await?;
    Effects::new().counts_changed(action.user_id).apply(&state).await;

    let message = "Der Beitrag wurde als ungelesen markiert.";
    let url = action.back_url_outside_thread(params.return_to.as_deref());

    helpers::flash_or_json(&action.session, &action.headers, message, &url).await
}

#[debug_handler]
pub async fn mark_all_read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    headers: HeaderMap,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let forum_ids = list_forum_ids(&ctx);

    let marked = messages::mark_all_read(user.user_id, &forum_ids, &state.pool).await?;

    let deleted = if ctx.settings.delete_read_notifications == Some(true) {
        notifications::delete_for_forums(user.user_id, &forum_ids, &MESSAGE_NOTIFICATION_TYPES, &state.pool).await?
    } else {
        0
    };

    if marked > 0 || deleted > 0 {
        Effects::new().counts_changed(user.user_id).apply(&state).await;
    }

    let fallback = paths::forum_url(&ctx, ctx.current_forum.as_deref());
    let url = return_url(&ctx.config, &ctx.visible_forums, &headers, params.return_to.as_deref(), &fallback, None);

    Ok(Redirect::to(&url).into_response())
}
