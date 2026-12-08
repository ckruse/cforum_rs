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
use axum::routing::get;
use cf_domains::{AppState, media};
use cf_web_base::{
    assets, error, helpers, message_targets, middlewares, page_cache, paths, robots, thread_queries, view_options,
    views,
};

mod archive;
mod article_input;
mod articles;
mod blog;
mod comments;
mod compose;
mod feeds;
mod tags;
mod users;

pub fn router() -> Router<AppState> {
    Router::new().nest(
        "/__blog",
        Router::new()
            .route("/", get(articles::index))
            .route(
                "/new",
                get(compose::new)
                    .post(compose::create)
                    .layer(DefaultBodyLimit::max(media::BODY_LIMIT)),
            )
            .route("/feed", get(feeds::legacy))
            .route("/feed/atom", get(feeds::atom))
            .route("/feed/rss", get(feeds::rss))
            .route("/archive", get(archive::years))
            .route("/tags", get(tags::index))
            .route("/tags/{slug}", get(tags::show))
            .route("/users", get(users::index))
            .route("/users/{id}", get(users::show))
            .route("/{year}/{month}", get(archive::month))
            .route("/{year}/{month}/{day}/{slug}", get(articles::show))
            .route(
                "/{year}/{month}/{day}/{slug}/edit",
                get(compose::edit)
                    .post(compose::update)
                    .layer(DefaultBodyLimit::max(media::BODY_LIMIT)),
            )
            .route("/{year}/{month}/{day}/{slug}/{mid}/new", get(comments::new).post(comments::create))
            .route("/{year}/{month}/{day}/{slug}/{mid}/edit", get(comments::edit).post(comments::update)),
    )
}
