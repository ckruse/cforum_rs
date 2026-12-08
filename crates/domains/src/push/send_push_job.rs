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

use cf_core::CoreError;
use cf_jobs::{Job, WorkerJob};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use super::{DeliverPushJob, Payload, subscription_ids};
use crate::{AppState, accounts, notifications, paths, priv_messages};

const TITLE: &str = "SELFHTML Forum";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PushTarget {
    Notification(i64),
    PrivMessage(i64),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SendPushJob {
    pub target: PushTarget,
}

impl Job for SendPushJob {
    const NAME: &'static str = "SendPushJob";
    const QUEUE: &'static str = super::QUEUE;
}

struct Unread {
    user_id: i64,
    body: String,
    url: String,
    tag: String,
    renotify: bool,
}

impl SendPushJob {
    async fn unread(&self, state: &AppState, conn: &mut PgConnection) -> Result<Option<Unread>, CoreError> {
        match self.target {
            PushTarget::Notification(notification_id) => {
                let Some(row) = sqlx::query!(
                    "SELECT recipient_id, subject FROM notifications WHERE notification_id = $1 AND NOT is_read",
                    notification_id
                )
                .fetch_optional(&mut *conn)
                .await?
                else {
                    return Ok(None);
                };

                let url = paths::notification_url(&state.config, notification_id);

                let Some((thread_id, subject)) =
                    notifications::message_thread(row.recipient_id, notification_id, &mut *conn).await?
                else {
                    return Ok(Some(Unread {
                        user_id: row.recipient_id,
                        body: row.subject,
                        tag: url.clone(),
                        url,
                        renotify: false,
                    }));
                };

                let count = notifications::unread_thread_notification_ids(row.recipient_id, thread_id, &mut *conn)
                    .await?
                    .len();

                let body = if count > 1 {
                    format!("{count} neue Benachrichtigungen zu „{subject}“")
                } else {
                    row.subject
                };

                Ok(Some(Unread {
                    user_id: row.recipient_id,
                    body,
                    url,
                    tag: format!("thread-{thread_id}"),
                    renotify: true,
                }))
            }

            PushTarget::PrivMessage(priv_message_id) => {
                let Some(row) = sqlx::query!(
                    r#"
                    SELECT owner_id AS "owner_id!", sender_name, subject, thread_id,
                        (SELECT COUNT(*) FROM priv_messages unread
                         WHERE unread.owner_id = priv_messages.owner_id
                            AND unread.thread_id = priv_messages.thread_id
                            AND NOT unread.is_read) AS "unread!"
                    FROM priv_messages
                    WHERE priv_message_id = $1 AND owner_id IS NOT NULL AND NOT is_read
                    "#,
                    priv_message_id
                )
                .fetch_optional(&mut *conn)
                .await?
                else {
                    return Ok(None);
                };

                let body = if row.unread > 1 {
                    format!("{} neue private Nachrichten in „{}“", row.unread, row.subject)
                } else {
                    format!("Neue private Nachricht von {}: „{}“", row.sender_name, row.subject)
                };

                Ok(Some(Unread {
                    user_id: row.owner_id,
                    body,
                    url: paths::mail_url(&state.config, row.thread_id, priv_message_id),
                    tag: format!("mail-{}", row.thread_id),
                    renotify: true,
                }))
            }
        }
    }
}

pub async fn unread_count(user_id: i64, conn: &mut PgConnection) -> Result<i64, CoreError> {
    let notifications = notifications::count_notifications(user_id, &mut *conn).await?;
    let mails = priv_messages::count_mails(user_id, &mut *conn).await?;

    Ok(notifications.unread + mails.unread)
}

impl WorkerJob<AppState> for SendPushJob {
    async fn execute(&self, state: AppState, _job: &cf_jobs::Model) -> Result<(), cf_jobs::WorkerError> {
        if state.push.is_none() {
            return Ok(());
        }

        let mut conn = state.pool.acquire().await.map_err(CoreError::from)?;

        let Some(unread) = self.unread(&state, &mut conn).await? else {
            return Ok(());
        };

        if state.live.is_online(unread.user_id) {
            return Ok(());
        }

        if accounts::get_active_user(unread.user_id, &mut *conn).await?.is_none() {
            return Ok(());
        }

        let badge = unread_count(unread.user_id, &mut conn).await?;

        let payload = Payload {
            title: TITLE.to_owned(),
            body: unread.body,
            url: unread.url,
            tag: unread.tag,
            renotify: unread.renotify,
            target: self.target,
            badge,
        };

        let jobs = subscription_ids(unread.user_id, &mut *conn)
            .await?
            .into_iter()
            .map(|push_subscription_id| DeliverPushJob {
                push_subscription_id,
                user_id: unread.user_id,
                payload: payload.clone(),
            })
            .collect::<Vec<_>>();

        cf_jobs::enqueue_many(jobs, &mut conn).await.map_err(CoreError::from)?;

        Ok(())
    }
}
