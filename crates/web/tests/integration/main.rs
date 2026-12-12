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

use std::collections::HashMap;
use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::header::AsHeaderName;
use axum::http::{Response, header};
use axum::{Extension, Router};
use cf_core::config::Config;
use cf_domains::AppState;
use cf_domains::accounts::User;
use cf_domains::badges::BadgeType;
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_fixtures::{BadgeBuilder, BadgeUserBuilder, ForumBuilder, UserBuilder};
use cf_web::{DynSessionStore, MokaStore};
use sqlx::PgPool;
use tower_cookies::cookie::time::{Duration, OffsetDateTime};
use tower_cookies::cookie::{Cookie, CookieJar};
use tower_sessions::SessionStore;
use tower_sessions::session::{Id, Record};

mod admin;
mod admin_advent;
mod admin_badge_groups;
mod admin_badges;
mod admin_database;
mod admin_events;
mod admin_forums;
mod admin_groups;
mod admin_images;
mod admin_redirections;
mod admin_search_sections;
mod admin_settings;
mod advent;
mod api;
mod archive;
mod assets;
mod badges;
mod blog;
mod blog_authoring;
mod blog_comments;
mod cites;
mod csrf;
mod deletion;
mod edit;
mod events;
mod export;
mod feeds;
mod flag;
mod help;
mod interesting;
mod invisible_threads;
mod live;
mod locked;
mod mails;
mod mark_all_read;
mod message_versions;
mod messages;
mod moderation;
mod new_answer;
mod new_thread;
mod no_answer;
mod notifications;
mod passwords;
mod portal;
mod profile;
mod pwa;
mod registrations;
mod remember_me;
mod review;
mod search;
mod security_headers;
mod session_store;
mod sessions;
mod share;
mod spam;
mod stats;
mod subscriptions;
mod tags;
mod thread_moderation;
mod threads;
mod url_rewrite;
mod users;
mod view_all;
mod view_options;
mod votes;

pub const SESSION_COOKIE: &str = "cforum_session";
pub const REGISTRATION_FORM: &str = "cf_form_registration";
pub const RESEND_CONFIRMATION_FORM: &str = "cf_form_resend_confirmation";
pub const PASSWORD_RESET_FORM: &str = "cf_form_password_reset";
pub const NEW_THREAD_FORM: &str = "cf_form_new_thread";
pub const NEW_ANSWER_FORM: &str = "cf_form_new_answer";
pub const NEW_MAIL_FORM: &str = "cf_form_new_mail";
pub const FLAG_FORM: &str = "cf_form_flag";

// needed because of otherwise circular dependencies

pub struct App {
    pub state: AppState,
    pub store: MokaStore,
    pub router: Router,
}

impl App {
    pub async fn new(pool: PgPool) -> Self {
        Self::with_config(pool, cf_fixtures::config()).await
    }

    pub async fn with_config(pool: PgPool, config: Config) -> Self {
        let state = AppState::from_parts(pool, config).await.unwrap();
        let store = MokaStore::new(100);
        let router = cf_web::routes(state.clone(), DynSessionStore::new(store.clone()))
            .unwrap()
            .layer(Extension(ConnectInfo(SocketAddr::from(([192, 168, 0, 1], 4711)))));

        Self { state, store, router }
    }
}

pub async fn session_with(store: &MokaStore, data: &[(&str, serde_json::Value)]) -> Id {
    let mut record = Record {
        id: Id::default(),
        data: data
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect::<HashMap<_, _>>(),
        expiry_date: OffsetDateTime::now_utc() + Duration::hours(1),
    };

    store.create(&mut record).await.unwrap();
    record.id
}

pub async fn logged_in_session(store: &MokaStore, user: &User) -> Id {
    session_with(
        store,
        &[
            ("user_id", user.user_id.into()),
            ("session_version", user.session_version.into()),
        ],
    )
    .await
}

pub fn session_cookie(id: Id) -> String {
    format!("{SESSION_COOKIE}={id}")
}

pub async fn get_as(app: &App, user: &User, path: &str) -> Response<Body> {
    let session = logged_in_session(&app.store, user).await;

    cf_fixtures::get(path)
        .cookie(session_cookie(session))
        .send(&app.router)
        .await
}

pub async fn post_as(app: &App, user: &User, path: &str, form: &[(&str, &str)]) -> Response<Body> {
    let session = logged_in_session(&app.store, user).await;

    cf_fixtures::post(path)
        .form(form)
        .cookie(session_cookie(session))
        .send(&app.router)
        .await
}

pub async fn admin(pool: &PgPool) -> User {
    UserBuilder::new().username("Chefin").admin(true).create(pool).await
}

pub async fn moderator(pool: &PgPool) -> User {
    let user = UserBuilder::new().username("Moderator").create(pool).await;
    let badge = BadgeBuilder::new()
        .badge_type(BadgeType::ModeratorTools)
        .create(pool)
        .await;
    BadgeUserBuilder::new().user(&user).badge(&badge).create(pool).await;

    user
}

pub async fn public_forum(pool: &PgPool, slug: &str) -> Forum {
    ForumBuilder::new()
        .slug(slug)
        .name(format!("Forum {slug}"))
        .guest_access(AccessLevel::Read)
        .user_access(AccessLevel::Read)
        .create(pool)
        .await
}

pub fn form_cookie(config: &Config, name: &str, age_secs: i64) -> String {
    let started = jiff::Timestamp::now() - jiff::SignedDuration::from_secs(age_secs);
    let mut jar = CookieJar::new();
    jar.signed_mut(&config.cookie_key)
        .add(Cookie::new(name.to_owned(), started.as_second().to_string()));

    jar.get(name).unwrap().stripped().to_string()
}

pub fn signed_remember_me(config: &Config, token: &str) -> String {
    let mut jar = CookieJar::new();
    jar.signed_mut(&config.cookie_key)
        .add(Cookie::new("remember_me", token.to_owned()));

    jar.get("remember_me").unwrap().stripped().to_string()
}

pub fn set_cookie(response: &Response<Body>, name: &str) -> Option<Cookie<'static>> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| Cookie::parse(value.to_str().ok()?.to_owned()).ok())
        .find(|cookie| cookie.name() == name)
}

pub fn signed_value(config: &Config, cookie: Cookie<'static>) -> Option<String> {
    let mut jar = CookieJar::new();
    jar.add_original(cookie);
    jar.signed(&config.cookie_key)
        .get("remember_me")
        .map(|cookie| cookie.value().to_owned())
}

pub fn is_removal(cookie: &Cookie<'_>) -> bool {
    cookie.value().is_empty()
        && cookie
            .expires_datetime()
            .is_some_and(|expires| expires < OffsetDateTime::now_utc())
}

pub fn session_id(cookie: &Cookie<'_>) -> Id {
    cookie.value().parse().expect("valid session id")
}

pub async fn body_text(response: Response<Body>) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

pub async fn flash(store: &MokaStore, response: &Response<Body>) -> Option<serde_json::Value> {
    let cookie = set_cookie(response, SESSION_COOKIE)?;
    let record = store.load(&session_id(&cookie)).await.unwrap()?;

    record.data.get("flash").cloned()
}

pub fn header(response: &Response<Body>, name: impl AsHeaderName) -> Option<&str> {
    response.headers().get(name).and_then(|value| value.to_str().ok())
}

pub fn location(response: &Response<Body>) -> Option<&str> {
    header(response, header::LOCATION)
}

pub fn robots(response: &Response<Body>) -> Option<&str> {
    header(response, "x-robots-tag")
}

pub fn x_cache(response: &Response<Body>) -> Option<&str> {
    header(response, "x-cache")
}
