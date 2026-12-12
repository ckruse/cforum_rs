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
use axum::routing::{get, post};
use cf_domains::AppState;
use cf_web_base::{assets, error, helpers, middlewares, paths, view_options, views};

mod admin;

pub fn router() -> Router<AppState> {
    Router::new().nest(
        "/admin",
        Router::new()
            .route("/", get(admin::show))
            .route("/page-cache", post(admin::reset_page_cache))
            .route("/audit", get(admin::audit::index))
            .route("/settings", get(admin::settings::edit).post(admin::settings::update))
            .route("/new-profiles", get(admin::new_profiles::index))
            .nest(
                "/database",
                Router::new()
                    .route("/", get(admin::database::index))
                    .route("/tables", get(admin::database::tables))
                    .route("/tables/{name}", get(admin::database::table))
                    .route("/indexes", get(admin::database::indexes))
                    .route("/queries", get(admin::database::queries))
                    .route("/activity", get(admin::database::activity)),
            )
            .nest(
                "/users",
                Router::new()
                    .route("/", get(admin::users::index).post(admin::users::create))
                    .route("/new", get(admin::users::new))
                    .route("/{id}/edit", get(admin::users::edit).post(admin::users::update))
                    .route("/{id}/delete", get(admin::users::delete_confirm).post(admin::users::delete))
                    .route("/{id}/badges", post(admin::users::grant_badge))
                    .route("/{id}/badges/{badge_user_id}/active", post(admin::users::set_badge_active))
                    .route("/{id}/badges/{badge_user_id}/delete", post(admin::users::revoke_badge)),
            )
            .nest(
                "/forums",
                Router::new()
                    .route("/", get(admin::forums::index).post(admin::forums::create))
                    .route("/new", get(admin::forums::new))
                    .route("/{id}/edit", get(admin::forums::edit).post(admin::forums::update))
                    .route("/{id}/delete", get(admin::forums::delete_confirm).post(admin::forums::delete))
                    .route("/{id}/settings", get(admin::settings::edit_forum).post(admin::settings::update_forum)),
            )
            .nest(
                "/groups",
                Router::new()
                    .route("/", get(admin::groups::index).post(admin::groups::create))
                    .route("/new", get(admin::groups::new))
                    .route("/{id}/edit", get(admin::groups::edit).post(admin::groups::update))
                    .route("/{id}/delete", post(admin::groups::delete)),
            )
            .nest(
                "/badges",
                Router::new()
                    .route("/", get(admin::badges::index).post(admin::badges::create))
                    .route("/new", get(admin::badges::new))
                    .route("/{id}/edit", get(admin::badges::edit).post(admin::badges::update))
                    .route("/{id}/delete", post(admin::badges::delete)),
            )
            .nest(
                "/badge-groups",
                Router::new()
                    .route("/", get(admin::badge_groups::index).post(admin::badge_groups::create))
                    .route("/new", get(admin::badge_groups::new))
                    .route("/{id}/edit", get(admin::badge_groups::edit).post(admin::badge_groups::update))
                    .route("/{id}/delete", post(admin::badge_groups::delete)),
            )
            .nest(
                "/search-sections",
                Router::new()
                    .route("/", get(admin::search_sections::index).post(admin::search_sections::create))
                    .route("/new", get(admin::search_sections::new))
                    .route("/{id}/edit", get(admin::search_sections::edit).post(admin::search_sections::update))
                    .route(
                        "/{id}/delete",
                        get(admin::search_sections::delete_confirm).post(admin::search_sections::delete),
                    ),
            )
            .nest(
                "/redirections",
                Router::new()
                    .route("/", get(admin::redirections::index).post(admin::redirections::create))
                    .route("/new", get(admin::redirections::new))
                    .route("/{id}/edit", get(admin::redirections::edit).post(admin::redirections::update))
                    .route("/{id}/delete", post(admin::redirections::delete)),
            )
            .nest(
                "/events",
                Router::new()
                    .route("/", get(admin::events::index).post(admin::events::create))
                    .route("/new", get(admin::events::new))
                    .route("/{id}/edit", get(admin::events::edit).post(admin::events::update))
                    .route("/{id}/delete", post(admin::events::delete)),
            )
            .nest(
                "/advent-calendars",
                Router::new()
                    .route("/", get(admin::advent::index_years).post(admin::advent::create))
                    .route("/new", get(admin::advent::new))
                    .route("/{year}", get(admin::advent::index))
                    .route("/{year}/{id}/edit", get(admin::advent::edit).post(admin::advent::update))
                    .route("/{year}/{id}/delete", post(admin::advent::delete)),
            )
            .nest(
                "/images",
                Router::new()
                    .route("/", get(admin::images::index))
                    .route("/{id}", get(admin::images::show))
                    .route("/{id}/delete", post(admin::images::delete)),
            ),
    )
}
