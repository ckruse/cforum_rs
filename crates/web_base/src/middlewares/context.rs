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

use std::ops::Deref;
use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use axum::middleware::Next;
use axum::response::Response;
use cf_core::config::Config;
use cf_domains::abilities::session_access_forum;
use cf_domains::accounts::{ContextCount, SessionUser};
use cf_domains::forums::Forum;
use cf_domains::groups::AccessLevel;
use cf_domains::policies::{Actor, CreateThread, ModerateForum, Policy};
use cf_domains::search::sections;
use cf_domains::settings::{Options, PreloadedSettings};
use cf_domains::visibility::{Deleted, Visibility};
use cf_domains::{AppState, accounts, messages, moderation_queue, paths};
use tower_sessions::Session;

use crate::csp::OwnAssets;
use crate::error::WebError;
use crate::middlewares::url_rewrite::{HostForum, OriginalPath};
use crate::url_flags::{UrlFlags, url_flags};
use crate::view_options::cookie;
use crate::{helpers, telemetry, views};

#[cfg(test)]
mod tests;

const BACKGROUND_HEADER: &str = "cf-background";

pub const ANONYMOUS_COOKIE: &str = "cforum_user";

#[derive(Clone, Debug)]
pub struct Inner {
    pub url_flags: UrlFlags,
    pub current_user: Option<Arc<SessionUser>>,
    pub current_forum: Option<Arc<Forum>>,
    pub visible_forums: Vec<Arc<Forum>>,
    pub moderated_forums: Vec<Arc<Forum>>,
    pub settings: Arc<Options>,
    preloaded_settings: Arc<PreloadedSettings>,
    pub original_path: String,
    pub config: Arc<Config>,
    pub flash: Option<String>,
    pub is_blog: bool,
    pub counts: ContextCount,
    pub unread_messages: i64,
    pub can_moderate: bool,
    pub open_moderation_entries: Option<i64>,
    pub anonymous_uuid: Option<String>,
    pub header_search_sections: Vec<i32>,
    pub motds: Vec<String>,
    pub own_assets: bool,
    pub access_generation: u64,
    pub lock: Option<Lock>,
    pub request_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    Global,
    Forum,
}

pub struct LockNotice {
    pub text: &'static str,
    pub settings_url: String,
}

#[derive(Debug, Clone)]
pub struct Ctx(Arc<Inner>);

impl Deref for Ctx {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl Ctx {
    pub fn site_name(&self) -> &str {
        match self.current_forum.as_deref() {
            Some(forum) if self.is_blog => &forum.name,
            _ => "SELFHTML Forum",
        }
    }

    pub fn title_infos(&self) -> String {
        if self.current_user.is_none() {
            return String::new();
        }

        views::layout::title_infos(&self.settings, &self.counts, self.unread_messages)
    }

    pub fn forum_name(&self) -> &str {
        self.current_forum.as_deref().map_or("alle Foren", |f| f.name.as_str())
    }

    pub fn holiday(&self) -> Option<views::layout::Holiday> {
        views::layout::holiday(cf_core::time::today())
    }

    pub fn view_all_active(&self) -> bool {
        self.url_flags.view_all
    }

    pub fn view_all_in(&self, forum_id: i64) -> bool {
        self.url_flags.view_all && self.moderated_forums.iter().any(|f| f.forum_id == forum_id)
    }

    pub fn view_all_forum_ids(&self) -> Vec<i64> {
        if !self.url_flags.view_all {
            return Vec::new();
        }

        self.moderated_forums.iter().map(|f| f.forum_id).collect()
    }

    pub fn css_resource(&self) -> Option<&str> {
        self.settings.css_ressource.as_deref().filter(|s| !s.trim().is_empty())
    }

    pub fn js_resource(&self) -> Option<&str> {
        self.settings.js_ressource.as_deref().filter(|s| !s.trim().is_empty())
    }

    pub fn is_admin(&self) -> bool {
        self.current_user.as_ref().is_some_and(|u| u.admin)
    }

    pub fn admin_lock_notice(&self) -> Option<LockNotice> {
        if !self.is_admin() {
            return None;
        }

        match (self.lock?, self.current_forum.as_deref()) {
            (Lock::Forum, Some(forum)) => Some(LockNotice {
                text: "Dieses Forum ist gesperrt. Nur Admins haben Zugriff.",
                settings_url: paths::admin_forum_settings_url(&self.config, forum.forum_id),
            }),
            _ => Some(LockNotice {
                text: "Das Foren-System ist gesperrt. Nur Admins haben Zugriff.",
                settings_url: paths::admin_settings_url(&self.config),
            }),
        }
    }

    pub fn may_create_thread(&self) -> bool {
        match self.current_forum.as_deref() {
            Some(forum) => CreateThread::new(self.actor(), forum).allowed(),
            None => self
                .visible_forums
                .iter()
                .any(|forum| CreateThread::new(self.actor(), forum).allowed()),
        }
    }

    pub fn error_reporting(&self) -> bool {
        self.config.appsignal_frontend_key.is_some()
    }

    pub fn revision(&self) -> &'static str {
        cf_telemetry::revision()
    }

    pub fn reportable_request_id(&self) -> Option<&str> {
        self.current_user.as_ref().and(self.request_id.as_deref())
    }

    pub fn user_id(&self) -> Option<i64> {
        self.current_user.as_ref().map(|u| u.user_id)
    }

    pub fn with_counts(&self, counts: ContextCount) -> Self {
        Self(Arc::new(Inner {
            counts,
            ..(*self.0).clone()
        }))
    }

    pub fn without_own_assets(&self) -> Self {
        Self(Arc::new(Inner {
            own_assets: false,
            ..(*self.0).clone()
        }))
    }

    pub fn settings_for(&self, forum: &Forum) -> Arc<Options> {
        merge_user_settings(self.current_user.as_deref(), self.preloaded_settings.get(Some(forum.forum_id)))
    }

    pub fn actor(&self) -> Actor<'_> {
        Actor::new(self.current_user.as_deref(), self.anonymous_uuid.as_deref())
    }

    pub fn is_current_forum(&self, forum: &Forum) -> bool {
        self.current_forum
            .as_ref()
            .is_some_and(|f| f.forum_id == forum.forum_id)
    }

    pub fn is_forum_index(&self, forum: Option<&Forum>) -> bool {
        match forum {
            Some(forum) => self.original_path == format!("/{}", forum.slug),
            None => self.original_path == "/all",
        }
    }
}

pub async fn load(State(state): State<AppState>, session: Session, mut request: Request, next: Next) -> Response {
    let access_generation = state.live.access_generation();
    let current_user = session_user(&state, &session).await;
    let is_admin = current_user.as_ref().is_some_and(|u| u.admin);
    let visible_forums = visible_forums(&state, current_user.as_deref());

    let requested_forum = request.extensions().get::<Arc<Forum>>().cloned();
    let hidden_forum = requested_forum
        .as_ref()
        .is_some_and(|forum| !visible_forums.iter().any(|f| f.forum_id == forum.forum_id));
    let current_forum = if hidden_forum { None } else { requested_forum };

    let lock = lock(&state, current_forum.as_deref());
    let blocked = !is_admin
        && match lock {
            Some(Lock::Global) => !lock_exempt(request.uri().path()),
            Some(Lock::Forum) => true,
            None => false,
        };
    let visible_forums = if is_admin {
        visible_forums
    } else {
        visible_forums
            .into_iter()
            .filter(|forum| !locked(&state, Some(forum.forum_id)))
            .collect()
    };

    let anonymous = current_user.is_none();
    let original_path = original_path(&request);
    let header_search_sections =
        header_search_sections(&state, &visible_forums, current_forum.as_deref(), &original_path);
    let preloaded_settings = state.preloaded_settings();
    let settings = merge_user_settings(
        current_user.as_deref(),
        preloaded_settings.get(current_forum.as_ref().map(|f| f.forum_id)),
    );

    let unread_messages = unread_messages(&state, current_user.as_deref(), &settings, &visible_forums).await;
    let moderated_forums = moderated_forums(current_user.as_deref(), &visible_forums);
    let can_moderate = can_moderate(current_user.as_deref(), current_forum.as_deref(), &moderated_forums);
    let open_moderation_entries = open_moderation_entries(&state, &moderated_forums).await;

    let ctx = Ctx(Arc::new(Inner {
        url_flags: url_flags(request.uri().query(), !anonymous, can_moderate),
        settings,
        preloaded_settings,
        counts: counts(&state, current_user.as_deref()).await,
        unread_messages,
        flash: if background_request(request.headers()) {
            None
        } else {
            take_flash(&session).await
        },
        can_moderate,
        open_moderation_entries,
        anonymous_uuid: anonymous_uuid(&request, !anonymous),
        original_path,
        header_search_sections,
        motds: motds(&state.settings(None), &state.settings(current_forum.as_ref().map(|f| f.forum_id))),
        is_blog: request.extensions().get::<HostForum>().is_some(),
        own_assets: true,
        access_generation,
        request_id: request
            .headers()
            .get(telemetry::REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
        config: state.config.clone(),
        current_user,
        current_forum,
        visible_forums,
        moderated_forums,
        lock,
    }));

    let own_assets = OwnAssets::from_settings(&ctx.settings);

    let mut response = if hidden_forum {
        WebError::NotFound.response(ctx)
    } else if blocked {
        WebError::Locked.response(ctx)
    } else {
        request.extensions_mut().insert(ctx.clone());
        let response = next.run(request).await;

        match response.extensions().get::<Arc<WebError>>().cloned() {
            Some(err) => err.response(ctx),
            None => response,
        }
    };

    if !anonymous && let Some(own) = own_assets {
        response.extensions_mut().insert(own);
    }

    response
}

fn locked(state: &AppState, forum_id: Option<i64>) -> bool {
    state.settings(forum_id).locked == Some(true)
}

fn lock(state: &AppState, forum: Option<&Forum>) -> Option<Lock> {
    if locked(state, None) {
        Some(Lock::Global)
    } else if forum.is_some_and(|forum| locked(state, Some(forum.forum_id))) {
        Some(Lock::Forum)
    } else {
        None
    }
}

fn lock_exempt(path: &str) -> bool {
    matches!(path, "/login" | "/logout")
}

fn background_request(headers: &HeaderMap) -> bool {
    headers.contains_key(BACKGROUND_HEADER)
        || headers
            .get(header::UPGRADE)
            .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"websocket"))
        || helpers::wants_json(headers)
}

async fn take_flash(session: &Session) -> Option<String> {
    let flash = session.get("flash").await.ok().flatten()?;
    let _ = session.remove::<String>("flash").await;

    Some(flash)
}

async fn session_user(state: &AppState, session: &Session) -> Option<Arc<SessionUser>> {
    let user_id: i64 = session.get("user_id").await.unwrap_or(None)?;
    let user = state.session_user(user_id).await?;

    let version: Option<i32> = session.get("session_version").await.unwrap_or(None);

    if version == Some(user.session_version) {
        Some(user)
    } else {
        let _ = session.flush().await;
        None
    }
}

pub async fn unread_messages(
    state: &AppState,
    user: Option<&SessionUser>,
    settings: &Options,
    visible_forums: &[Arc<Forum>],
) -> i64 {
    let Some(user) = user else {
        return 0;
    };

    if settings.show_new_messages_since_last_visit_in_title != Some(true) {
        return 0;
    }

    let vis = Visibility {
        forum_ids: visible_forums.iter().map(|f| f.forum_id).collect(),
        user_id: Some(user.user_id),
        view_all_forum_ids: Vec::new(),
        deleted: Deleted::Hide,
    };

    messages::count_unread_by_forum(&vis, &state.pool)
        .await
        .inspect_err(|e| tracing::error!(e = ?e, user_id = user.user_id, "could not count unread messages"))
        .map(|counts| counts.values().map(|c| c.messages).sum())
        .unwrap_or_default()
}

fn header_search_sections(
    state: &AppState,
    visible_forums: &[Arc<Forum>],
    current_forum: Option<&Forum>,
    path: &str,
) -> Vec<i32> {
    let visible = sections::visible_sections(&state.search_sections(), visible_forums);

    sections::header_sections(&visible, current_forum, path.starts_with("/cites"))
}

fn motds(global: &Options, forum: &Options) -> Vec<String> {
    let mut motds: Vec<String> = Vec::new();

    for motd in [global.motd.as_deref(), forum.motd.as_deref()].into_iter().flatten() {
        if !motd.trim().is_empty() && !motds.iter().any(|m| m == motd) {
            motds.push(motd.to_owned());
        }
    }

    motds
}

fn visible_forums(state: &AppState, user: Option<&SessionUser>) -> Vec<Arc<Forum>> {
    state
        .forums()
        .iter()
        .filter(|f| session_access_forum(user, f, AccessLevel::Read))
        .cloned()
        .collect()
}

fn merge_user_settings(user: Option<&SessionUser>, forum_settings: Arc<Options>) -> Arc<Options> {
    match user.and_then(|user| user.settings.as_ref()) {
        Some(user_settings) => Arc::new(user_settings.or(&forum_settings)),
        None => forum_settings,
    }
}

async fn counts(state: &AppState, user: Option<&SessionUser>) -> ContextCount {
    let Some(user) = user else {
        return ContextCount::default();
    };

    accounts::count_infos(user.user_id, &state.pool)
        .await
        .inspect_err(|e| tracing::error!(e = ?e, user_id = user.user_id, "could not count"))
        .unwrap_or_default()
}

fn moderated_forums(user: Option<&SessionUser>, visible_forums: &[Arc<Forum>]) -> Vec<Arc<Forum>> {
    let Some(user) = user else {
        return Vec::new();
    };

    visible_forums
        .iter()
        .filter(|forum| ModerateForum::new(Actor::new(Some(user), None), forum).allowed())
        .cloned()
        .collect()
}

async fn open_moderation_entries(state: &AppState, moderated_forums: &[Arc<Forum>]) -> Option<i64> {
    if moderated_forums.is_empty() {
        return None;
    }

    let forum_ids = moderated_forums.iter().map(|forum| forum.forum_id).collect::<Vec<_>>();

    let mut conn = state
        .pool
        .acquire()
        .await
        .inspect_err(|e| tracing::error!(e = ?e, "could not acquire connection"))
        .ok()?;

    let count = moderation_queue::count_open_entries(&forum_ids, &mut conn)
        .await
        .inspect_err(|e| tracing::error!(e = ?e, "could not count moderation queue"))
        .unwrap_or_default();

    Some(count)
}

fn can_moderate(user: Option<&SessionUser>, forum: Option<&Forum>, moderated_forums: &[Arc<Forum>]) -> bool {
    match (user, forum) {
        (Some(user), Some(forum)) => ModerateForum::new(Actor::new(Some(user), None), forum).allowed(),
        (Some(_), None) => !moderated_forums.is_empty(),
        (None, _) => false,
    }
}

fn anonymous_uuid(request: &Request, signed_in: bool) -> Option<String> {
    if signed_in {
        return None;
    }

    cookie(request.headers(), ANONYMOUS_COOKIE)
        .filter(|uuid| !uuid.is_empty())
        .map(str::to_owned)
}

fn original_path(request: &Request) -> String {
    request
        .extensions()
        .get::<OriginalPath>()
        .map(|OriginalPath(s)| s.clone())
        .unwrap_or_default()
}

impl<S: Send + Sync> FromRequestParts<S> for Ctx {
    type Rejection = WebError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| WebError::Internal("request context missing".to_owned()))
    }
}
