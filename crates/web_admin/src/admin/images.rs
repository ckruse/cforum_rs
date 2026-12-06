/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::media::{self, ListedImage, Medium};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::form::Form;
use cf_web_base::thread_queries::visibility;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, ConfirmInput, PageLink};
use crate::middlewares::auth::Admin;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::view_options::ViewOptions;
use crate::views::admin::AdminSubnav;
use crate::views::threads::ThreadListBuilder;
use crate::views::users::message_headers;

const IMAGES_PER_PAGE: i64 = 50;

struct ImageView {
    image: ListedImage,
    thumb_url: String,
    owner_url: Option<String>,
    details_url: String,
    delete_url: String,
}

fn image_view(ctx: &Ctx, image: ListedImage) -> ImageView {
    ImageView {
        thumb_url: format!("{}?size=thumb", domain_paths::image_url(&ctx.config, &image.filename)),
        owner_url: image.owner_id.map(|owner_id| paths::user_url(ctx, owner_id)),
        details_url: domain_paths::admin_image_url(&ctx.config, image.medium_id),
        delete_url: domain_paths::admin_delete_image_url(&ctx.config, image.medium_id),
        image,
    }
}

async fn load_image(state: &AppState, medium_id: i64) -> Result<Medium, WebError> {
    media::get_image(medium_id, &state.pool)
        .await?
        .ok_or(WebError::NotFound)
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/images/index.html.j2")]
struct IndexTpl {
    ctx: Ctx,
    title: &'static str,
    subnav: AdminSubnav,
    images: Vec<ImageView>,
    page_links: Vec<PageLink>,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    vopts: ViewOptions,
) -> Result<Response, WebError> {
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let mut conn = state.pool.acquire().await?;

    let image_page = media::list_images(page, IMAGES_PER_PAGE, &mut conn)
        .await?
        .ok_or(WebError::NotFound)?;

    let base_url = domain_paths::admin_images_url(&ctx.config);
    let page_links = helpers::pagination(page, image_page.pages, &base_url, &ctx.url_flags, &[]);
    let images = image_page
        .images
        .into_iter()
        .map(|image| image_view(&ctx, image))
        .collect();

    Ok(IndexTpl {
        title: "Bilder",
        subnav: AdminSubnav::new(&ctx),
        images,
        page_links,
        ctx,
    }
    .into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/images/show.html.j2")]
struct ShowTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    image: Medium,
    image_url: String,
    medium_url: String,
    headers: Vec<String>,
    index_url: String,
    delete_url: String,
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    _: Admin,
    Path(medium_id): Path<i64>,
) -> Result<Response, WebError> {
    let image = load_image(&state, medium_id).await?;
    let mut conn = state.pool.acquire().await?;
    let messages = media::image_messages(image.medium_id, &visibility(&ctx), &mut conn).await?;

    let current_url = domain_paths::admin_image_url(&ctx.config, image.medium_id);
    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let headers = message_headers(&builder, &messages, "", 3);
    let image_url = domain_paths::image_url(&ctx.config, &image.filename);

    Ok(ShowTpl {
        title: format!("Bild „{}“", image.orig_name),
        subnav: AdminSubnav::new(&ctx),
        medium_url: format!("{image_url}?size=medium"),
        image_url,
        headers,
        index_url: domain_paths::admin_images_url(&ctx.config),
        delete_url: domain_paths::admin_delete_image_url(&ctx.config, image.medium_id),
        image,
        ctx,
    }
    .into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "admin/images/delete.html.j2")]
struct DeleteTpl {
    ctx: Ctx,
    title: String,
    subnav: AdminSubnav,
    image: Medium,
    delete_url: String,
    cancel_url: String,
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(admin): Admin,
    session: Session,
    Path(medium_id): Path<i64>,
    Form(input): Form<ConfirmInput>,
) -> Result<Response, WebError> {
    let image = load_image(&state, medium_id).await?;

    if !input.confirmed() {
        return Ok(DeleteTpl {
            title: format!("Bild „{}“ löschen", image.orig_name),
            subnav: AdminSubnav::new(&ctx),
            delete_url: domain_paths::admin_delete_image_url(&ctx.config, image.medium_id),
            cancel_url: domain_paths::admin_image_url(&ctx.config, image.medium_id),
            image,
            ctx,
        }
        .into_response());
    }

    let mut conn = state.pool.acquire().await?;
    media::delete(&state.config.media_dir, &image, Some(admin.user_id), &mut conn).await?;

    session
        .insert("flash", format!("Das Bild „{}“ wurde gelöscht.", image.orig_name))
        .await?;

    Ok(Redirect::to(&domain_paths::admin_images_url(&ctx.config)).into_response())
}
