use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use cf_domains::accounts::SessionUser;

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
