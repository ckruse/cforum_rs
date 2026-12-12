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

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use cf_domains::AppState;
use cf_web_base::{
    assets, error, helpers, image_upload, message_input, middlewares, page_cache, paths, return_url, robots,
    search_filter, spam, thread_queries, view_options, views,
};

mod advent;
mod api;
mod badges;
mod cites;
mod events;
mod help;
mod images;
mod mails;
mod notifications;
mod portal;
mod pwa;
mod review;
mod search;
mod tags;

pub fn router(state: &AppState) -> Router<AppState> {
    let attend_limit = from_fn_with_state(state.limits.attend_ip.clone(), middlewares::rate_limit::by_ip);

    Router::new()
        .route("/", get(portal::index))
        .route("/manifest.webmanifest", get(pwa::manifest))
        .route("/offline", get(pwa::offline))
        .route("/notifications", get(notifications::index))
        .route("/notifications/batch", post(notifications::batch))
        .route("/notifications/{id}", get(notifications::show))
        .route("/notifications/{id}/unread", post(notifications::unread))
        .route("/notifications/{id}/delete", post(notifications::delete))
        .nest(
            "/api",
            Router::new()
                .route("/users", get(api::users))
                .route("/preview", post(api::preview))
                .route("/tags", get(api::tags))
                .route("/images", post(api::upload_image).layer(DefaultBodyLimit::max(cf_domains::media::BODY_LIMIT))),
        )
        .route("/images/{filename}", get(images::show))
        .route("/mails", get(mails::index).post(mails::create))
        .route("/mails/new", get(mails::new))
        .route("/mails/{thread_id}", get(mails::show))
        .route("/mails/{thread_id}/delete", post(mails::delete_thread))
        .route("/mails/{thread_id}/{id}/unread", post(mails::unread))
        .route("/mails/{thread_id}/{id}/delete", post(mails::delete))
        .route("/advent", get(advent::index))
        .route("/advent/{year}", get(advent::show))
        .route("/review", get(review::index))
        .route("/review/{year}", get(review::show))
        .route("/review/{year}/share", get(review::share))
        .route("/help", get(help::index))
        .route("/search", get(search::index))
        .route("/badges", get(badges::index))
        .route("/badges/{slug}", get(badges::show))
        .nest(
            "/tags",
            Router::new()
                .route("/", get(tags::index).post(tags::create))
                .route("/new", get(tags::new))
                .route("/{name}", get(tags::show))
                .route("/{name}/delete", post(tags::delete))
                .route("/{name}/merge", get(tags::edit_merge).post(tags::merge))
                .route("/{name}/edit", get(tags::edit).post(tags::update))
                .route("/{name}/feed.atom", get(tags::feed))
                .route("/{name}/synonyms/new", get(tags::new_synonym).post(tags::create_synonym))
                .route("/{name}/synonyms/{id}/edit", get(tags::edit_synonym).post(tags::update_synonym))
                .route("/{name}/synonyms/{id}/delete", post(tags::delete_synonym)),
        )
        .nest(
            "/cites",
            Router::new()
                .route("/", get(cites::index).post(cites::create))
                .route("/new", get(cites::new))
                .route("/voting", get(cites::index_voting))
                .route("/{id}", get(cites::show).post(cites::update))
                .route("/{id}/edit", get(cites::edit))
                .route("/{id}/vote", post(cites::vote))
                .route("/{id}/delete", post(cites::delete)),
        )
        .nest(
            "/events",
            Router::new()
                .route("/", get(events::index))
                .route("/{id}", get(events::show))
                .route("/{id}/attendees", post(events::create.layer(attend_limit)))
                .route("/{id}/attendees/new", get(events::new))
                .route("/{id}/attendees/{attendee_id}", post(events::update))
                .route("/{id}/attendees/{attendee_id}/edit", get(events::edit))
                .route("/{id}/attendees/{attendee_id}/delete", post(events::delete)),
        )
}
