use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::response::IntoResponse;
use cf_domains::paths;
use tower_sessions::Session;

use crate::middlewares::context::Ctx;

#[derive(Template, WebTemplate)]
#[template(path = "portal/index.html.j2")]
struct Index<'a> {
    ctx: Ctx,
    title: &'a str,
}

#[debug_handler]
pub async fn index(session: Session, ctx: Ctx) -> impl IntoResponse {
    Index { ctx, title: "" }
}
