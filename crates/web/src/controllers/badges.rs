use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use cf_domains::badges::{Badge, Holder, ListedBadge};
use cf_domains::{AppState, badges};

use crate::error::WebError;
use crate::helpers;
use crate::middlewares::context::Ctx;
use crate::views::badges::description_html;

#[derive(Debug, Template, WebTemplate)]
#[template(path = "badges/index.html.j2")]
pub struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    badges: Vec<ListedBadge>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<impl IntoResponse, WebError> {
    let badges = badges::list_badges(&state.pool).await?;

    Ok(IndexTpl {
        ctx,
        title: "Medaillen",
        badges,
    })
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "badges/show.html.j2")]
pub struct ShowTpl {
    ctx: Ctx,
    title: String,
    badge: Badge,
    description: Option<String>,
    holders: Vec<Holder>,
}

#[debug_handler]
pub async fn show(State(state): State<AppState>, ctx: Ctx, Path(slug): Path<String>) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;

    let Some(badge) = badges::get_badge_by_slug(&slug, &mut *conn).await? else {
        return Ok(WebError::NotFound.response(ctx));
    };

    let holders = badges::list_holders(badge.badge_id, &mut *conn).await?;

    Ok(ShowTpl {
        title: format!("Medaille „{}“", badge.name),
        description: description_html(&ctx, &badge),
        ctx,
        badge,
        holders,
    }
    .into_response())
}
