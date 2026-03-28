use std::collections::HashMap;

use axum::extract::{FromRequestParts, Path};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::Response;
use cf_domains::AppState;
use cf_domains::effects::Effects;
use cf_domains::page_cache::Site;
use cf_domains::tags::{self, Tag};
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;

pub struct TagAction {
    pub ctx: Ctx,
    pub state: AppState,
    pub session: Session,
    pub tag: Tag,
}

impl TagAction {
    pub async fn invalidate_tag_page(&self) {
        let path = format!("/tags/{}", self.tag.slug);
        Effects::new().page(Site::Forum, path).apply(&self.state).await;
    }

    pub async fn redirect(&self, flash: &str, url: &str) -> Result<Response, WebError> {
        self.session.insert("flash", flash).await?;

        Ok(helpers::redirect(StatusCode::SEE_OTHER, url))
    }
}

impl FromRequestParts<AppState> for TagAction {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        CurrentUser::from_request_parts(parts, state).await?;
        let ctx = Ctx::from_request_parts(parts, state).await?;
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|(_, msg)| WebError::Internal(msg.to_owned()))?;
        let Path(params) = Path::<HashMap<String, String>>::from_request_parts(parts, state)
            .await
            .map_err(|_| WebError::NotFound)?;

        let slug = params.get("name").ok_or(WebError::NotFound)?;
        let tag = tags::get_tag_by_slug(slug, &state.pool)
            .await?
            .ok_or(WebError::NotFound)?;

        Ok(Self {
            state: state.clone(),
            ctx,
            session,
            tag,
        })
    }
}
