use axum::debug_handler;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::Response;
use cf_domains::paths as domain_paths;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::{blog, helpers};

#[debug_handler]
pub async fn index(ctx: Ctx) -> Result<Response, WebError> {
    blog::blog_forum(&ctx)?;

    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &domain_paths::users_url(&ctx.config)))
}

#[debug_handler]
pub async fn show(ctx: Ctx, Path(id): Path<String>) -> Result<Response, WebError> {
    blog::blog_forum(&ctx)?;
    let user_id = id.parse::<i64>().map_err(|_| WebError::NotFound)?;

    Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &domain_paths::user_url(&ctx.config, user_id)))
}
