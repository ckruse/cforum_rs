use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use cf_domains::accounts::SessionUser;
use cf_domains::forums::Forum;

use crate::error::WebError;
use crate::middlewares::context::Ctx;

pub struct CurrentUser(pub Arc<SessionUser>);

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;

        match ctx.current_user.clone() {
            Some(user) => Ok(Self(user)),
            None => Err(WebError::Forbidden),
        }
    }
}

pub struct Admin(pub Arc<SessionUser>);

impl<S: Send + Sync> FromRequestParts<S> for Admin {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;

        match ctx.current_user.clone() {
            Some(user) if user.admin => Ok(Self(user)),
            _ => Err(WebError::Forbidden),
        }
    }
}

pub struct Moderator {
    pub user: Arc<SessionUser>,
    pub forums: Vec<Arc<Forum>>,
}

impl<S: Send + Sync> FromRequestParts<S> for Moderator {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let ctx = Ctx::from_request_parts(parts, state).await?;

        match ctx.current_user.clone() {
            Some(user) if !ctx.moderated_forums.is_empty() => Ok(Self {
                user,
                forums: ctx.moderated_forums.clone(),
            }),
            _ => Err(WebError::Forbidden),
        }
    }
}
