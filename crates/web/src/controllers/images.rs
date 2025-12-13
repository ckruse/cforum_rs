use std::collections::HashMap;

use askama::Template;
use askama_web::WebTemplate;
use axum::body::Body;
use axum::debug_handler;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use cf_domains::media::Medium;
use cf_domains::policies::{DeleteImage, ListImages, Policy};
use cf_domains::{AppState, media, paths as domain_paths};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::thread_queries::visibility;
use crate::view_options::ViewOptions;
use crate::views::images::{self as views, ImageView, image_view};
use crate::views::threads::ThreadListBuilder;
use crate::views::users::message_headers;

const IMAGES_PER_PAGE: i64 = 50;

const CACHED: HeaderValue = HeaderValue::from_static("public, max-age=2592000");
const UNCACHED: HeaderValue = HeaderValue::from_static("no-store");
const SVG_POLICY: HeaderValue =
    HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'");

pub async fn show(
    State(state): State<AppState>,
    Path(filename): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    request: Request,
) -> Result<Response, WebError> {
    let size = params.get("size").map(String::as_str);

    let Some(served) = media::delivery(&state.config.media_dir, &filename, size, &state.pool).await? else {
        return Err(WebError::NotFound);
    };

    let Ok(response) = ServeFile::new(&served.file).oneshot(request).await;

    if response.status() == StatusCode::NOT_FOUND {
        return Err(WebError::NotFound);
    }

    let mut response = response.map(Body::new).into_response();
    let content_type =
        HeaderValue::from_str(&served.content_type).map_err(|error| WebError::Internal(error.to_string()))?;
    let headers = response.headers_mut();

    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(header::CACHE_CONTROL, if served.lasting { CACHED } else { UNCACHED });

    if served.content_type == "image/svg+xml" {
        headers.insert(header::CONTENT_SECURITY_POLICY, SVG_POLICY);
    }

    Ok(response)
}

#[derive(Template, WebTemplate)]
#[template(path = "images/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    images: Vec<ImageView>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx, vopts: ViewOptions) -> Result<Response, WebError> {
    ListImages::new(ctx.actor()).check()?;

    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let mut conn = state.pool.acquire().await?;

    let image_page = media::list_images(page, IMAGES_PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let base_url = domain_paths::images_url(&ctx.config);
    let page_links = helpers::pagination(page, image_page.pages, &base_url, &ctx.url_flags, &[]);
    let images = image_page
        .images
        .into_iter()
        .map(|image| image_view(&ctx, image))
        .collect();

    Ok(IndexTpl {
        title: "Bilder",
        images,
        page_links,
        ctx,
    }
    .into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "images/details.html.j2")]
struct DetailsTpl {
    ctx: Ctx,
    title: String,
    image_url: String,
    medium_url: String,
    headers: Vec<String>,
    index_url: Option<String>,
    delete_url: Option<String>,
}

#[debug_handler]
pub async fn details(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(medium_id): Path<i64>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    let image = media::get_image(medium_id, &mut *conn)
        .await?
        .ok_or(WebError::NotFound)?;
    let messages = media::image_messages(image.medium_id, &visibility(&ctx), &mut conn).await?;

    let current_url = domain_paths::image_details_url(&ctx.config, image.medium_id);
    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let headers = message_headers(&builder, &messages, "");

    let image_url = domain_paths::image_url(&ctx.config, &image.filename);
    let index_url = if ListImages::new(ctx.actor()).allowed() {
        Some(domain_paths::images_url(&ctx.config))
    } else {
        None
    };

    Ok(DetailsTpl {
        title: format!("Bild „{}“", image.orig_name),
        medium_url: format!("{image_url}?size=medium"),
        image_url,
        headers,
        index_url,
        delete_url: views::delete_url(&ctx, image.medium_id),
        ctx,
    }
    .into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "images/confirm_delete.html.j2")]
struct ConfirmDeleteTpl {
    ctx: Ctx,
    title: String,
    image: Medium,
    action_url: String,
    cancel_url: String,
}

#[debug_handler]
pub async fn delete_confirm(
    State(state): State<AppState>,
    ctx: Ctx,
    Path(medium_id): Path<i64>,
) -> Result<Response, WebError> {
    let image = media::get_image(medium_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    DeleteImage::new(ctx.actor()).check()?;

    Ok(ConfirmDeleteTpl {
        title: format!("Bild „{}“ löschen", image.orig_name),
        action_url: domain_paths::delete_image_url(&ctx.config, image.medium_id),
        cancel_url: domain_paths::image_details_url(&ctx.config, image.medium_id),
        image,
        ctx,
    }
    .into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    ctx: Ctx,
    session: Session,
    Path(medium_id): Path<i64>,
) -> Result<Response, WebError> {
    let image = media::get_image(medium_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    DeleteImage::new(ctx.actor()).check()?;

    let mut conn = state.pool.acquire().await?;
    media::delete(&state.config.media_dir, &image, Some(user.user_id), &mut conn).await?;

    session.insert("flash", "Das Bild wurde gelöscht.").await?;

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &domain_paths::images_url(&ctx.config)))
}
