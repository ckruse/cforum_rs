use axum::extract::{Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Json, debug_handler};
use cf_domains::{AppState, profiles};
use serde::{Deserialize, Serialize};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::paths;

const MAX_SUGGESTIONS: i64 = 10;

#[derive(Debug, Default, Deserialize)]
pub struct UsersParams {
    #[serde(default)]
    s: String,
}

#[derive(Debug, Serialize)]
pub struct FoundUser {
    user_id: i64,
    username: String,
    avatar: Option<String>,
}

#[debug_handler]
pub async fn users(
    State(state): State<AppState>,
    ctx: Ctx,
    Query(params): Query<UsersParams>,
) -> Result<impl IntoResponse, WebError> {
    let term = params.s.trim();

    let users = if term.is_empty() {
        Vec::new()
    } else {
        let except = ctx.current_user.as_deref().map(|user| user.user_id);
        profiles::suggest_users(term, except, MAX_SUGGESTIONS, &state.pool).await?
    };

    let found = users
        .into_iter()
        .map(|user| FoundUser {
            avatar: paths::avatar_url(&ctx.config, Some(&user)),
            user_id: user.user_id,
            username: user.username,
        })
        .collect::<Vec<_>>();

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], Json(found)))
}
