use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::AppState;
use cf_domains::forums::Forum;
use cf_domains::policies::{CreateThread, ModerateForum, Policy};
use cf_domains::settings::{OpenClose, SortOrder};
use cf_domains::threads::{Thread, tree};
use sqlx::PgPool;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, writable_forums};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::middlewares::thread_slug::ThreadSlug;
use crate::paths;
use crate::return_url::return_url;
use crate::thread_queries::base_query;

pub struct ThreadAction {
    pub ctx: Ctx,
    pub pool: PgPool,
    pub session: Session,
    pub headers: HeaderMap,
    pub user_id: i64,
    pub thread: Thread,
}

impl ThreadAction {
    pub async fn redirect(&self, flash: &str, return_to: Option<&str>) -> Result<Response, WebError> {
        if helpers::wants_json(&self.headers) {
            return Ok(helpers::json_message(flash));
        }

        self.session.insert("flash", flash).await?;

        let anchor = format!("t{}", self.thread.thread_id);
        let fallback = paths::forum_url(&self.ctx, self.ctx.current_forum.as_deref());
        let url = return_url(&self.ctx.config, &self.headers, return_to, &fallback, Some(&anchor));

        Ok(Redirect::to(&url).into_response())
    }

    pub fn moderated_forum(&self) -> Result<&Forum, WebError> {
        let forum = helpers::thread_forum(&self.ctx, &self.thread).ok_or(WebError::NotFound)?;
        ModerateForum::new(self.ctx.actor(), forum).check()?;

        Ok(forum)
    }
}

impl FromRequestParts<AppState> for ThreadAction {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let CurrentUser(current_user) = CurrentUser::from_request_parts(parts, state).await?;
        let ctx = Ctx::from_request_parts(parts, state).await?;
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|(_, msg)| WebError::Internal(msg.to_owned()))?;
        let ThreadSlug(slug) = ThreadSlug::from_request_parts(parts, state).await?;

        let thread = base_query(&ctx)
            .slug(slug)
            .hide_invisible(false)
            .with_messages(true)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        Ok(Self {
            headers: parts.headers.clone(),
            pool: state.pool.clone(),
            user_id: current_user.user_id,
            ctx,
            session,
            thread,
        })
    }
}

pub fn auto_open_state(ctx: &Ctx, thread: &Thread) -> OpenClose {
    let settings = &ctx.settings;
    let all_read = thread
        .tree(settings.sort_messages.unwrap_or(SortOrder::Ascending))
        .is_some_and(|t| t.all_read());

    let open =
        tree::is_open(None, settings.open_close_default, settings.open_close_close_when_read == Some(true), all_read);

    if open { OpenClose::Open } else { OpenClose::Closed }
}

pub fn check_create_access(ctx: &Ctx) -> Result<(), WebError> {
    match ctx.current_forum.as_deref() {
        Some(forum) => Ok(CreateThread::new(ctx.actor(), forum).check()?),
        None if writable_forums(ctx).is_empty() => Err(WebError::Forbidden),
        None => Ok(()),
    }
}

pub fn target_forum(ctx: &Ctx, forum_id: Option<i64>) -> Option<Arc<Forum>> {
    match &ctx.current_forum {
        Some(forum) => Some(forum.clone()),
        None => writable_forums(ctx)
            .into_iter()
            .find(|forum| Some(forum.forum_id) == forum_id),
    }
}
