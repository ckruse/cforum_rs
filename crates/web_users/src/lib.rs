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
use cf_web_base::middlewares::rate_limit;
use cf_web_base::{assets, error, helpers, middlewares, paths, robots, spam, thread_queries, view_options, views};

mod push;
mod sessions;
mod users;

pub fn router(state: &AppState) -> Router<AppState> {
    let login_limit = from_fn_with_state(state.limits.login_ip.clone(), rate_limit::by_ip);
    let register_limit = from_fn_with_state(state.limits.register_ip.clone(), rate_limit::by_ip);
    let confirm_limit = from_fn_with_state(state.limits.register_confirm_ip.clone(), rate_limit::by_ip);
    let resend_limit = from_fn_with_state(state.limits.register_resend_ip.clone(), rate_limit::by_ip);
    let reset_limit = from_fn_with_state(state.limits.password_reset_ip.clone(), rate_limit::by_ip);
    let reset_confirm_limit = from_fn_with_state(state.limits.password_confirm_ip.clone(), rate_limit::by_ip);
    let change_limit = from_fn_with_state(state.limits.password_change_ip.clone(), rate_limit::by_ip);
    let delete_limit = from_fn_with_state(state.limits.account_delete_ip.clone(), rate_limit::by_ip);
    let export_limit = from_fn_with_state(state.limits.account_export_ip.clone(), rate_limit::by_ip);

    Router::new()
        .route("/login", get(sessions::new).post(sessions::create.layer(login_limit)))
        .route("/logout", post(sessions::logout))
        .route("/push/read", post(push::read))
        .route("/push/subscriptions", post(push::subscribe))
        .route("/push/subscriptions/unsubscribe", post(push::unsubscribe))
        .route("/push/subscriptions/reactivate", post(push::reactivate))
        .route("/push/subscriptions/{id}/delete", post(push::delete))
        .route("/register/new", get(users::register::new).post(users::register::create.layer(register_limit)))
        .route("/register/success", get(users::register::created))
        .route(
            "/register/confirm",
            get(users::register::show_confirm).post(users::register::confirm.layer(confirm_limit.clone())),
        )
        .route("/register/resend", get(users::register::new_resend).post(users::register::resend.layer(resend_limit)))
        .route(
            "/passwords/change",
            get(users::passwords::show_change).post(users::passwords::change.layer(change_limit)),
        )
        .route("/passwords/reset", get(users::passwords::new).post(users::passwords::create.layer(reset_limit)))
        .route(
            "/passwords/confirm",
            get(users::passwords::edit).post(users::passwords::update.layer(reset_confirm_limit)),
        )
        .nest(
            "/users",
            Router::new()
                .route("/", get(users::index))
                .route("/deletion-started", get(users::deletion::started))
                .route(
                    "/confirm-email",
                    get(users::profile::show_confirm_email).post(users::profile::confirm_email.layer(confirm_limit)),
                )
                .route("/{id}", get(users::show))
                .route("/{id}/delete", get(users::deletion::confirm).post(users::deletion::delete.layer(delete_limit)))
                .route("/{id}/edit", get(users::profile::edit).post(users::profile::update))
                .route("/{id}/email-change/discard", post(users::profile::discard_email_change))
                .route("/{id}/export", get(users::export::show).post(users::export::create.layer(export_limit)))
                .route("/{id}/export/download", get(users::export::download))
                .route(
                    "/{id}/avatar",
                    post(users::avatar::upload).layer(DefaultBodyLimit::max(cf_domains::media::BODY_LIMIT)),
                )
                .route("/{id}/avatar/delete", post(users::avatar::delete))
                .route("/{id}/messages", get(users::messages))
                .route("/{id}/scores", get(users::scores))
                .route("/{id}/votes", get(users::votes))
                .route("/{id}/review/{year}", get(users::review::show))
                .route("/{id}/review/{year}/share", get(users::review::share)),
        )
}
