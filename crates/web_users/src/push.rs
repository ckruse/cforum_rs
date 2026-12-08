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

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Json, debug_handler};
use cf_core::CoreError;
use cf_domains::AppState;
use cf_domains::effects::Effects;
use cf_domains::push::{self, PushSubscription, PushTarget};
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use tower_sessions::Session;

use crate::error::{ApiError, WebError};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::paths;

const SESSION_KEY: &str = "push_subscriptions";

#[derive(Debug, Deserialize)]
pub struct SubscriptionKeys {
    p256dh: String,
    auth: String,
}

#[derive(Debug, Deserialize)]
pub struct SubscribeRequest {
    endpoint: String,
    keys: SubscriptionKeys,
}

#[derive(Debug, Deserialize)]
pub struct UnsubscribeRequest {
    endpoint: String,
}

#[derive(Debug, Deserialize)]
pub struct ReadRequest {
    target: PushTarget,
}

#[derive(Debug, Serialize)]
pub struct ReadResponse {
    badge: i64,
}

pub struct Device {
    pub push_subscription_id: i64,
    pub endpoint: String,
    pub label: String,
    pub created_at: DateTime,
    pub last_used_at: Option<DateTime>,
    pub active: bool,
}

pub struct PushSettings {
    pub public_key: String,
    pub devices: Vec<Device>,
}

pub fn device_label(user_agent: Option<&str>) -> String {
    let Some(agent) = user_agent else {
        return "Unbekanntes Gerät".to_owned();
    };

    let browser = [
        ("Edg/", "Edge"),
        ("OPR/", "Opera"),
        ("SamsungBrowser/", "Samsung Internet"),
        ("Firefox/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .into_iter()
    .find(|(needle, _)| agent.contains(needle))
    .map_or("Browser", |(_, name)| name);

    let system = [
        ("Android", "Android"),
        ("iPhone", "iOS"),
        ("iPad", "iPadOS"),
        ("Windows", "Windows"),
        ("Mac OS X", "macOS"),
        ("CrOS", "ChromeOS"),
        ("Linux", "Linux"),
    ]
    .into_iter()
    .find(|(needle, _)| agent.contains(needle))
    .map(|(_, name)| name);

    match system {
        Some(system) => format!("{browser} auf {system}"),
        None => browser.to_owned(),
    }
}

fn device(subscription: PushSubscription) -> Device {
    Device {
        push_subscription_id: subscription.push_subscription_id,
        label: device_label(subscription.user_agent.as_deref()),
        endpoint: subscription.endpoint,
        created_at: subscription.created_at,
        last_used_at: subscription.last_used_at,
        active: subscription.deactivated_at.is_none(),
    }
}

pub async fn settings(state: &AppState, user_id: i64) -> Result<Option<PushSettings>, WebError> {
    let Some(push) = state.push.as_ref() else {
        return Ok(None);
    };

    let devices = push::list(user_id, &state.pool)
        .await?
        .into_iter()
        .map(device)
        .collect();

    Ok(Some(PushSettings {
        public_key: push.public_key().to_owned(),
        devices,
    }))
}

#[debug_handler]
pub async fn subscribe(
    State(state): State<AppState>,
    session: Session,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(request): Json<SubscribeRequest>,
) -> Result<Response, ApiError> {
    if state.push.is_none() {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }

    if push::validate(&request.endpoint, &request.keys.p256dh, &request.keys.auth).is_err() {
        return Ok(StatusCode::UNPROCESSABLE_ENTITY.into_response());
    }

    let user_agent = headers.get(header::USER_AGENT).and_then(|value| value.to_str().ok());
    let mut conn = state.pool.acquire().await?;

    let push_subscription_id = push::subscribe(
        user.user_id,
        &request.endpoint,
        &request.keys.p256dh,
        &request.keys.auth,
        user_agent,
        &mut conn,
    )
    .await?;

    remember_device(&session, push_subscription_id).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn session_devices(session: &Session) -> Result<Vec<i64>, tower_sessions::session::Error> {
    Ok(session.get::<Vec<i64>>(SESSION_KEY).await?.unwrap_or_default())
}

async fn remember_device(session: &Session, push_subscription_id: i64) -> Result<(), tower_sessions::session::Error> {
    let mut ids = session_devices(session).await?;

    if !ids.contains(&push_subscription_id) {
        ids.push(push_subscription_id);
        session.insert(SESSION_KEY, ids).await?;
    }

    Ok(())
}

pub async fn deactivate_devices(
    state: &AppState,
    session: &Session,
    user_id: i64,
    endpoint: Option<&str>,
) -> Result<(), CoreError> {
    if let Some(endpoint) = endpoint {
        push::deactivate(user_id, endpoint, &state.pool).await?;
    }

    let ids = session_devices(session)
        .await
        .map_err(|error| CoreError::General(error.to_string()))?;

    if ids.is_empty() {
        return Ok(());
    }

    push::deactivate_many(user_id, &ids, &state.pool).await?;

    Ok(())
}

#[debug_handler]
pub async fn unsubscribe(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Json(request): Json<UnsubscribeRequest>,
) -> Result<Response, ApiError> {
    push::unsubscribe(user.user_id, &request.endpoint, &state.pool).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}

#[debug_handler]
pub async fn read(
    State(state): State<AppState>,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Json(request): Json<ReadRequest>,
) -> Result<Response, ApiError> {
    let delete_read = ctx.settings.delete_read_notifications == Some(true);
    let mut conn = state.pool.acquire().await?;

    if !push::mark_read(user.user_id, request.target, delete_read, &mut conn).await? {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }

    Effects::new().counts_changed(user.user_id).apply(&state).await;

    let badge = push::unread_count(user.user_id, &mut conn).await?;

    Ok(Json(ReadResponse { badge }).into_response())
}

#[debug_handler]
pub async fn reactivate(
    State(state): State<AppState>,
    session: Session,
    CurrentUser(user): CurrentUser,
    Json(request): Json<UnsubscribeRequest>,
) -> Result<Response, ApiError> {
    if state.push.is_none() {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }

    let Some(push_subscription_id) = push::reactivate(user.user_id, &request.endpoint, &state.pool).await? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };

    remember_device(&session, push_subscription_id).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}

#[debug_handler]
pub async fn delete(
    State(state): State<AppState>,
    session: Session,
    ctx: Ctx,
    CurrentUser(user): CurrentUser,
    Path(push_subscription_id): Path<i64>,
) -> Result<Response, WebError> {
    if push::delete(user.user_id, push_subscription_id, &state.pool).await? == 0 {
        return Err(WebError::NotFound);
    }

    session.insert("flash", "Das Gerät wurde entfernt.").await?;

    Ok(Redirect::to(&format!("{}#push", paths::edit_user_url(&ctx, user.user_id))).into_response())
}

#[cfg(test)]
mod tests {
    use super::device_label;

    #[test]
    fn labels_devices_by_user_agent() {
        let firefox_android = "Mozilla/5.0 (Android 15; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0";
        let safari_iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like \
                             Gecko) Version/26.1 Mobile/15E148 Safari/604.1";
        let edge_windows = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
                            Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0";
        let chrome_mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) \
                          Chrome/143.0.0.0 Safari/537.36";

        assert_eq!("Firefox auf Android", device_label(Some(firefox_android)));
        assert_eq!("Safari auf iOS", device_label(Some(safari_iphone)));
        assert_eq!("Edge auf Windows", device_label(Some(edge_windows)));
        assert_eq!("Chrome auf macOS", device_label(Some(chrome_mac)));
        assert_eq!("Browser", device_label(Some("curl/8.0")));
        assert_eq!("Unbekanntes Gerät", device_label(None));
    }
}
