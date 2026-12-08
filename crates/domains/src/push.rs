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

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use cf_core::CoreError;
use cf_core::config::{Config, PushConfig};
use cf_jobs::EnqueueOpts;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection, PgExecutor};
use web_push_native::jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair};

use crate::{notifications, priv_messages};

mod cleanup_job;
mod deliver_push_job;
mod send_push_job;

#[cfg(test)]
mod tests;

pub use cleanup_job::PushSubscriptionCleanupJob;
pub use deliver_push_job::{DeliverPushJob, Outcome, outcome};
pub use send_push_job::{PushTarget, SendPushJob, unread_count};

pub const QUEUE: &str = "push";

const PRIVATE_KEY_LENGTH: usize = 32;
const MAX_ENDPOINT_LENGTH: usize = 2048;
const MAX_KEY_LENGTH: usize = 256;
const MAX_USER_AGENT_LENGTH: usize = 512;
const MAX_SUBSCRIPTIONS_PER_USER: i64 = 20;

const PUSH_SERVICE_HOSTS: &[&str] = &["fcm.googleapis.com", "updates.push.services.mozilla.com"];
const PUSH_SERVICE_DOMAINS: &[&str] = &["push.apple.com", "notify.windows.com"];

#[derive(thiserror::Error, Debug)]
pub enum PushError {
    #[error("VAPID_PRIVATE_KEY is not valid base64url: {0}")]
    KeyEncoding(#[from] base64::DecodeError),

    #[error("VAPID_PRIVATE_KEY is not a valid P-256 key: {0}")]
    Key(String),

    #[error("could not create HTTP client: {0}")]
    Client(#[from] reqwest::Error),
}

pub struct Push {
    key_pair: ES256KeyPair,
    subject: String,
    public_key: String,
    client: reqwest::Client,
}

impl fmt::Debug for Push {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Push")
            .field("subject", &self.subject)
            .field("public_key", &self.public_key)
            .finish_non_exhaustive()
    }
}

impl Push {
    pub fn from_config(config: &PushConfig) -> Result<Self, PushError> {
        let raw = URL_SAFE_NO_PAD.decode(config.vapid_private_key.trim())?;

        if raw.len() != PRIVATE_KEY_LENGTH {
            return Err(PushError::Key(format!("expected {PRIVATE_KEY_LENGTH} bytes, got {}", raw.len())));
        }

        let key_pair = ES256KeyPair::from_bytes(&raw).map_err(|error| PushError::Key(error.to_string()))?;
        let public_key = public_key(&key_pair);

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;

        Ok(Self {
            key_pair,
            subject: config.vapid_subject.clone(),
            public_key,
            client,
        })
    }

    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    pub(crate) fn key_pair(&self) -> &ES256KeyPair {
        &self.key_pair
    }

    pub(crate) fn subject(&self) -> &str {
        &self.subject
    }

    pub(crate) fn client(&self) -> &reqwest::Client {
        &self.client
    }
}

pub struct GeneratedKeys {
    pub private_key: String,
    pub public_key: String,
}

pub fn generate_keys() -> GeneratedKeys {
    let key_pair = ES256KeyPair::generate();

    GeneratedKeys {
        private_key: URL_SAFE_NO_PAD.encode(key_pair.to_bytes()),
        public_key: public_key(&key_pair),
    }
}

fn public_key(key_pair: &ES256KeyPair) -> String {
    URL_SAFE_NO_PAD.encode(key_pair.public_key().public_key().to_bytes_uncompressed())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PushSubscription {
    pub push_subscription_id: i64,
    pub user_id: i64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    pub user_agent: Option<String>,
    pub created_at: DateTime,
    pub last_used_at: Option<DateTime>,
    pub deactivated_at: Option<DateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Payload {
    pub title: String,
    pub body: String,
    pub url: String,
    pub tag: String,
    pub renotify: bool,
    pub target: PushTarget,
    pub badge: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidSubscription {
    Endpoint,
    Keys,
}

fn push_service_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();

    PUSH_SERVICE_HOSTS.contains(&host.as_str())
        || PUSH_SERVICE_DOMAINS.iter().any(|domain| {
            host.strip_suffix(domain)
                .is_some_and(|prefix| prefix.len() > 1 && prefix.ends_with('.'))
        })
}

fn push_service_endpoint(endpoint: &str) -> bool {
    let Ok(url) = url::Url::parse(endpoint) else {
        return false;
    };

    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.host(), Some(url::Host::Domain(host)) if push_service_host(host))
}

pub fn validate(endpoint: &str, p256dh: &str, auth: &str) -> Result<(), InvalidSubscription> {
    if endpoint.len() > MAX_ENDPOINT_LENGTH || !push_service_endpoint(endpoint) {
        return Err(InvalidSubscription::Endpoint);
    }

    let key_ok = |key: &str, len: usize| {
        key.len() <= MAX_KEY_LENGTH
            && URL_SAFE_NO_PAD
                .decode(key.trim_end_matches('='))
                .is_ok_and(|raw| raw.len() == len)
    };

    if !key_ok(p256dh, 65) || !key_ok(auth, 16) {
        return Err(InvalidSubscription::Keys);
    }

    Ok(())
}

pub async fn subscribe(
    user_id: i64,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
    user_agent: Option<&str>,
    db: &mut PgConnection,
) -> Result<i64, CoreError> {
    let user_agent = user_agent.map(|agent| agent.chars().take(MAX_USER_AGENT_LENGTH).collect::<String>());
    let mut tx = db.begin().await?;

    let push_subscription_id = sqlx::query_scalar!(
        r#"
        INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth, user_agent)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (endpoint) DO UPDATE
        SET user_id = EXCLUDED.user_id, p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth,
            user_agent = EXCLUDED.user_agent, created_at = NOW() AT TIME ZONE 'utc', last_used_at = NULL,
            deactivated_at = NULL
        RETURNING push_subscription_id
        "#,
        user_id,
        endpoint,
        p256dh.trim_end_matches('='),
        auth.trim_end_matches('='),
        user_agent
    )
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query!(
        r#"
        DELETE FROM push_subscriptions
        WHERE push_subscription_id IN (
            SELECT push_subscription_id
            FROM push_subscriptions
            WHERE user_id = $1
            ORDER BY COALESCE(last_used_at, created_at) DESC, push_subscription_id DESC
            OFFSET $2
        )
        "#,
        user_id,
        MAX_SUBSCRIPTIONS_PER_USER
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(push_subscription_id)
}

pub async fn unsubscribe(user_id: i64, endpoint: &str, db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let result = sqlx::query!("DELETE FROM push_subscriptions WHERE user_id = $1 AND endpoint = $2", user_id, endpoint)
        .execute(db)
        .await?;

    Ok(result.rows_affected())
}

pub async fn delete(user_id: i64, push_subscription_id: i64, db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        "DELETE FROM push_subscriptions WHERE user_id = $1 AND push_subscription_id = $2",
        user_id,
        push_subscription_id
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn deactivate(user_id: i64, endpoint: &str, db: impl PgExecutor<'_>) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        r#"
        UPDATE push_subscriptions
        SET deactivated_at = NOW() AT TIME ZONE 'utc'
        WHERE user_id = $1 AND endpoint = $2 AND deactivated_at IS NULL
        "#,
        user_id,
        endpoint
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn deactivate_many(
    user_id: i64,
    push_subscription_ids: &[i64],
    db: impl PgExecutor<'_>,
) -> Result<u64, CoreError> {
    let result = sqlx::query!(
        r#"
        UPDATE push_subscriptions
        SET deactivated_at = NOW() AT TIME ZONE 'utc'
        WHERE user_id = $1 AND push_subscription_id = ANY($2) AND deactivated_at IS NULL
        "#,
        user_id,
        push_subscription_ids
    )
    .execute(db)
    .await?;

    Ok(result.rows_affected())
}

pub async fn reactivate(user_id: i64, endpoint: &str, db: impl PgExecutor<'_>) -> Result<Option<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        UPDATE push_subscriptions
        SET deactivated_at = NULL
        WHERE user_id = $1 AND endpoint = $2
        RETURNING push_subscription_id
        "#,
        user_id,
        endpoint
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn list(user_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<PushSubscription>, CoreError> {
    sqlx::query_as!(
        PushSubscription,
        r#"
        SELECT push_subscription_id, user_id, endpoint, p256dh, auth, user_agent, created_at, last_used_at,
            deactivated_at
        FROM push_subscriptions
        WHERE user_id = $1
        ORDER BY created_at DESC, push_subscription_id DESC
        "#,
        user_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get(push_subscription_id: i64, db: impl PgExecutor<'_>) -> Result<Option<PushSubscription>, CoreError> {
    sqlx::query_as!(
        PushSubscription,
        r#"
        SELECT push_subscription_id, user_id, endpoint, p256dh, auth, user_agent, created_at, last_used_at,
            deactivated_at
        FROM push_subscriptions
        WHERE push_subscription_id = $1
        "#,
        push_subscription_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn subscription_ids(user_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT push_subscription_id
        FROM push_subscriptions
        WHERE user_id = $1 AND deactivated_at IS NULL
        ORDER BY push_subscription_id
        "#,
        user_id
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn has_subscriptions(user_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM push_subscriptions WHERE user_id = $1 AND deactivated_at IS NULL) AS "exists!""#,
        user_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub(crate) async fn touch(push_subscription_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!(
        "UPDATE push_subscriptions SET last_used_at = NOW() AT TIME ZONE 'utc' WHERE push_subscription_id = $1",
        push_subscription_id
    )
    .execute(db)
    .await?;

    Ok(())
}

pub(crate) async fn remove(push_subscription_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM push_subscriptions WHERE push_subscription_id = $1", push_subscription_id)
        .execute(db)
        .await?;

    Ok(())
}

pub async fn enqueue(
    config: &Config,
    user_id: i64,
    target: PushTarget,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    if config.push.is_none() || !has_subscriptions(user_id, &mut *db).await? {
        return Ok(());
    }

    cf_jobs::enqueue(SendPushJob { target }, EnqueueOpts::default(), db).await?;

    Ok(())
}

pub async fn mark_read(
    user_id: i64,
    target: PushTarget,
    delete_read: bool,
    db: &mut PgConnection,
) -> Result<bool, CoreError> {
    match target {
        PushTarget::Notification(notification_id) => {
            let mut ids = match notifications::message_thread(user_id, notification_id, &mut *db).await? {
                Some((thread_id, _)) => {
                    notifications::unread_thread_notification_ids(user_id, thread_id, &mut *db).await?
                }
                None => Vec::new(),
            };

            if !ids.contains(&notification_id) {
                ids.push(notification_id);
            }

            let affected = if delete_read {
                notifications::delete(user_id, Some(&ids), &mut *db).await?
            } else {
                notifications::mark_read(user_id, Some(&ids), true, &mut *db).await?
            };

            Ok(affected > 0)
        }

        PushTarget::PrivMessage(priv_message_id) => {
            let Some(thread_id) = sqlx::query_scalar!(
                "SELECT thread_id FROM priv_messages WHERE priv_message_id = $1 AND owner_id = $2",
                priv_message_id,
                user_id
            )
            .fetch_optional(&mut *db)
            .await?
            else {
                return Ok(false);
            };

            priv_messages::mark_thread_read(user_id, thread_id, &mut *db).await?;

            Ok(true)
        }
    }
}
