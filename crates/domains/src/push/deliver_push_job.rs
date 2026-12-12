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

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use cf_core::CoreError;
use cf_jobs::{Job, WorkerError, WorkerJob};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};
use web_push_native::p256::PublicKey;
use web_push_native::{Auth, WebPushBuilder};

use super::{Payload, Push, PushSubscription, get, remove, touch};
use crate::AppState;

const TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Serialize, Deserialize)]
pub struct DeliverPushJob {
    pub push_subscription_id: i64,
    pub user_id: i64,
    pub payload: Payload,
}

impl Job for DeliverPushJob {
    const NAME: &'static str = "DeliverPushJob";
    const QUEUE: &'static str = super::QUEUE;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Delivered,
    Gone,
    Rejected,
    Retry,
    RetryIn(SignedDuration),
}

pub fn outcome(status: u16, retry_after: Option<&str>) -> Outcome {
    let retry_later = || {
        retry_after
            .and_then(|value| value.trim().parse::<i64>().ok())
            .filter(|seconds| *seconds > 0)
            .map_or(Outcome::Retry, |seconds| Outcome::RetryIn(SignedDuration::from_secs(seconds)))
    };

    match status {
        200..=299 => Outcome::Delivered,
        404 | 410 => Outcome::Gone,
        429 | 500..=599 => retry_later(),
        _ => Outcome::Rejected,
    }
}

#[derive(thiserror::Error, Debug)]
enum DeliveryError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("could not build push request: {0}")]
    Build(String),

    #[error("could not send push request: {0}")]
    Send(#[from] reqwest::Error),
}

impl From<DeliveryError> for WorkerError {
    fn from(value: DeliveryError) -> Self {
        match value {
            DeliveryError::Core(error) => error.into(),
            DeliveryError::Build(_) => Self::Permanent(value.to_string()),
            DeliveryError::Send(_) => Self::Retry(value.to_string()),
        }
    }
}

fn keys(subscription: &PushSubscription) -> Option<(PublicKey, Auth)> {
    let p256dh = URL_SAFE_NO_PAD.decode(&subscription.p256dh).ok()?;
    let auth = URL_SAFE_NO_PAD.decode(&subscription.auth).ok()?;

    let public_key = PublicKey::from_sec1_bytes(&p256dh).ok()?;
    let auth = Auth::try_from(auth.as_slice()).ok()?;

    Some((public_key, auth))
}

async fn send(
    push: &Push,
    subscription: &PushSubscription,
    payload: &Payload,
) -> Result<Option<Outcome>, DeliveryError> {
    let Ok(endpoint) = subscription.endpoint.parse::<http::Uri>() else {
        return Ok(None);
    };

    let Some((public_key, auth)) = keys(subscription) else {
        return Ok(None);
    };

    let body = serde_json::to_vec(payload).map_err(|error| DeliveryError::Build(error.to_string()))?;

    let request = WebPushBuilder::new(endpoint, public_key, auth)
        .with_valid_duration(TTL)
        .with_vapid(push.key_pair(), push.subject())
        .build(body)
        .map_err(|error| DeliveryError::Build(error.to_string()))?;

    let request = reqwest::Request::try_from(request)?;
    let response = push.client().execute(request).await?;

    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok());

    Ok(Some(outcome(response.status().as_u16(), retry_after)))
}

impl WorkerJob<AppState> for DeliverPushJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), WorkerError> {
        let Some(push) = state.push.as_ref() else {
            return Ok(());
        };

        let Some(subscription) = get(self.push_subscription_id, &state.pool).await? else {
            return Ok(());
        };

        if subscription.user_id != self.user_id || subscription.deactivated_at.is_some() {
            return Ok(());
        }

        match send(push, &subscription, &self.payload).await? {
            Some(Outcome::Delivered) => touch(subscription.push_subscription_id, &state.pool).await?,

            None | Some(Outcome::Gone) => remove(subscription.push_subscription_id, &state.pool).await?,

            Some(Outcome::Rejected) => {
                return Err(WorkerError::Permanent(format!(
                    "push service rejected subscription #{}",
                    subscription.push_subscription_id
                )));
            }

            Some(Outcome::Retry) => {
                return Err(WorkerError::Retry(format!(
                    "push service unavailable for subscription #{}",
                    subscription.push_subscription_id
                )));
            }

            Some(Outcome::RetryIn(delay)) => {
                return Err(WorkerError::RetryIn(
                    format!("push service throttled subscription #{}", subscription.push_subscription_id),
                    delay,
                ));
            }
        }

        Ok(())
    }
}
