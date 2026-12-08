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
use axum::routing::{get, post};
use cf_domains::AppState;
use cf_web_base::{
    assets, error, helpers, identity, image_upload, message_input, middlewares, page_cache, paths, return_url, robots,
    search_filter, spam, thread_queries, url_flags, view_options, views,
};

mod archive;
mod display_options;
mod feeds;
mod invisible_threads;
mod marked;
mod messages;
mod moderation_queue;
mod stats;
mod threads;
mod url_rewrite;
mod watched;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/__rewrite/m/{id}", get(url_rewrite::message))
        .route("/__rewrite/t/{tid}/m/{mid}", get(url_rewrite::old_message))
        .route("/archiv", get(url_rewrite::archive))
        .route("/archiv/{year}", get(url_rewrite::archive_year))
        .route("/archiv/{year}/{part}", get(url_rewrite::archive_year_part))
        .route("/archiv/{year}/{month}/{thread}", get(url_rewrite::archive_month_thread))
        .route("/invisible", get(invisible_threads::index))
        .route("/interesting", get(marked::interesting))
        .route("/subscriptions", get(marked::subscriptions))
        .route("/watched", get(watched::index))
        .route("/view-options", post(display_options::update))
        .route("/share", post(threads::share).layer(DefaultBodyLimit::max(cf_domains::media::BODY_LIMIT)))
        .nest(
            "/moderation",
            Router::new()
                .route("/", get(moderation_queue::index))
                .route("/open", get(moderation_queue::index_open))
                .route("/{id}", get(moderation_queue::show).post(moderation_queue::update)),
        )
        .nest(
            "/all",
            Router::new()
                .route("/", get(threads::index))
                .route("/unanswered", get(threads::unanswered))
                .route("/threads/{id}/entry", get(threads::entry))
                .route("/archive", get(archive::years))
                .route("/stats", get(stats::index))
                .route("/feeds/atom", get(feeds::atom_index))
                .route("/feeds/atom/{thread_id}", get(feeds::atom_show))
                .route("/feeds/rss", get(feeds::rss_index))
                .route("/feeds/rss/{thread_id}", get(feeds::rss_show))
                .route("/new", get(threads::new).post(threads::create))
                .route("/mark-all-read", post(messages::mark_all_read))
                .route("/{year}", get(archive::months))
                .route("/{year}/{month}", get(archive::threads))
                .nest("/{year}/{month}/{day}/{slug}", thread_router()),
        )
}

pub fn message_actions_router() -> Router<AppState> {
    Router::new()
        .route("/{mid}/upvote", post(messages::upvote))
        .route("/{mid}/downvote", post(messages::downvote))
        .route("/{mid}/accept", post(messages::accept))
        .route("/{mid}/unaccept", post(messages::unaccept))
        .route("/{mid}/delete", get(messages::delete_confirm).post(messages::delete))
        .route("/{mid}/restore", post(messages::restore))
        .route("/{mid}/no-answer", get(messages::no_answer_confirm).post(messages::no_answer))
        .route("/{mid}/answer", post(messages::answer))
        .route("/{mid}/share", get(messages::share))
}

fn thread_router() -> Router<AppState> {
    Router::new()
        .route("/", get(threads::show_thread))
        .route("/{mid}", get(threads::show))
        .route("/{mid}/new", get(messages::new).post(messages::create))
        .route("/{mid}/edit", get(messages::edit).post(messages::update))
        .route("/{mid}/versions", get(messages::versions))
        .route("/{mid}/versions/{version_id}/delete", post(messages::delete_version))
        .route("/{mid}/subscribe", post(messages::subscribe))
        .route("/{mid}/unsubscribe", post(messages::unsubscribe))
        .route("/{mid}/interesting", post(messages::interesting))
        .route("/{mid}/boring", post(messages::boring))
        .route("/{mid}/unread", post(messages::unread))
        .route("/{mid}/retag", get(messages::edit_tags).post(messages::retag))
        .route("/{mid}/flag", get(messages::flag_confirm).post(messages::flag))
        .route("/{mid}/split", get(messages::split_confirm).post(messages::split))
        .route("/open", post(threads::open))
        .route("/close", post(threads::close))
        .route("/sticky", post(threads::sticky))
        .route("/unsticky", post(threads::unsticky))
        .route("/no-archive", post(threads::no_archive))
        .route("/do-archive", post(threads::do_archive))
        .route("/move", get(threads::move_form).post(threads::move_thread))
        .route("/hide", post(threads::hide))
        .route("/unhide", post(threads::unhide))
        .route("/mark-read", post(threads::mark_read))
        .merge(message_actions_router())
}
