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
use std::ops::ControlFlow;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use cf_domains::accounts::ContextCount;
use cf_domains::live::{Affected, ConnectionGuard, LiveEvent};
use cf_domains::rate_limit::ip_key;
use cf_domains::{AppState, accounts};
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::{Ctx, unread_messages};
use crate::middlewares::csrf;
use crate::thread_queries;
use crate::views::live::{self as views, Frame};

#[cfg(test)]
mod tests;

const PING_INTERVAL: Duration = Duration::from_secs(30);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_FRAME_SIZE: usize = 4096;
const MAX_THREADS: usize = 20;
const MAX_CONNECTIONS_PER_IP: usize = 20;
const COUNTS_DELAY_MS: std::ops::RangeInclusive<u64> = 2000..=5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Topic {
    User(i64),
    AllForums,
    Forum(i64),
    Thread(i64),
}

impl Topic {
    fn parse(topic: &str) -> Option<Self> {
        let (kind, id) = topic.split_once(':')?;

        match (kind, id) {
            ("forum", "all") => Some(Topic::AllForums),
            ("user", id) => id.parse().ok().map(Topic::User),
            ("forum", id) => id.parse().ok().map(Topic::Forum),
            ("thread", id) => id.parse().ok().map(Topic::Thread),
            _ => None,
        }
    }
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Topic::User(id) => write!(f, "user:{id}"),
            Topic::AllForums => write!(f, "forum:all"),
            Topic::Forum(id) => write!(f, "forum:{id}"),
            Topic::Thread(id) => write!(f, "thread:{id}"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Viewer {
    pub user_id: Option<i64>,
    pub forum_ids: Vec<i64>,
    pub counts_unread: bool,
}

impl Viewer {
    fn new(ctx: &Ctx) -> Self {
        Self {
            user_id: ctx.user_id(),
            forum_ids: ctx.visible_forums.iter().map(|f| f.forum_id).collect(),
            counts_unread: ctx.settings.show_new_messages_since_last_visit_in_title == Some(true),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Subscriptions {
    pub user: Option<i64>,
    pub forum: Option<Topic>,
    pub threads: Vec<i64>,
}

impl Subscriptions {
    fn forum_topic(&self, viewer: &Viewer, forum_id: i64) -> Option<Topic> {
        match self.forum? {
            Topic::AllForums if viewer.forum_ids.contains(&forum_id) => Some(Topic::AllForums),
            Topic::Forum(id) if id == forum_id => Some(Topic::Forum(id)),
            _ => None,
        }
    }

    fn thread_topic(&self, thread_id: i64) -> Option<Topic> {
        if self.threads.contains(&thread_id) {
            Some(Topic::Thread(thread_id))
        } else {
            None
        }
    }

    fn is_user(&self, user_id: i64) -> bool {
        self.user == Some(user_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    Send(Frame),
    Counts,
    Unread,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PendingCounts {
    pub deadline: Instant,
    pub infos: bool,
    pub unread: bool,
}

pub(crate) fn merge_pending(
    pending: Option<PendingCounts>,
    now: Instant,
    delay: Duration,
    infos: bool,
    unread: bool,
) -> PendingCounts {
    match pending {
        Some(p) => PendingCounts {
            deadline: p.deadline,
            infos: p.infos || infos,
            unread: p.unread || unread,
        },
        None => PendingCounts {
            deadline: now + delay,
            infos,
            unread,
        },
    }
}

#[derive(Debug, Clone)]
struct CountsCache {
    infos: ContextCount,
    unread: i64,
}

pub(crate) fn actions(viewer: &Viewer, subs: &Subscriptions, event: &LiveEvent) -> Vec<Action> {
    match event {
        LiveEvent::MessageCreated {
            forum_id,
            thread_id,
            message_id,
            new_thread,
        } => {
            let mut actions = [subs.forum_topic(viewer, *forum_id), subs.thread_topic(*thread_id)]
                .into_iter()
                .flatten()
                .map(|topic| {
                    Action::Send(Frame::MessageNew {
                        topic: topic.to_string(),
                        thread_id: *thread_id,
                        message_id: *message_id,
                        new_thread: *new_thread,
                    })
                })
                .collect::<Vec<_>>();

            if counts_unread_in(viewer, subs, *forum_id) {
                actions.push(Action::Unread);
            }

            actions
        }

        LiveEvent::ThreadChanged {
            forum_id, thread_id, ..
        } => [subs.forum_topic(viewer, *forum_id), subs.thread_topic(*thread_id)]
            .into_iter()
            .flatten()
            .map(|topic| {
                Action::Send(Frame::ThreadChanged {
                    topic: topic.to_string(),
                    thread_id: *thread_id,
                })
            })
            .collect(),

        LiveEvent::MessageScored {
            forum_id,
            thread_id,
            message_id,
            upvotes,
            downvotes,
        } => [subs.forum_topic(viewer, *forum_id), subs.thread_topic(*thread_id)]
            .into_iter()
            .flatten()
            .map(|topic| Action::Send(views::message_scored(topic.to_string(), *message_id, *upvotes, *downvotes)))
            .collect(),

        LiveEvent::NotificationsCreated(notifications) => {
            let mut actions = notifications
                .iter()
                .filter(|notification| subs.is_user(notification.user_id))
                .map(|notification| {
                    Action::Send(Frame::NotificationNew {
                        topic: Topic::User(notification.user_id).to_string(),
                        subject: notification.subject.clone(),
                        path: notification.path.clone(),
                    })
                })
                .collect::<Vec<_>>();

            if !actions.is_empty() {
                actions.push(Action::Counts);
            }

            actions
        }

        LiveEvent::PrivMessageCreated {
            user_id,
            sender,
            subject,
            path,
        } if subs.is_user(*user_id) => vec![
            Action::Send(Frame::MailNew {
                topic: Topic::User(*user_id).to_string(),
                sender: sender.clone(),
                subject: subject.clone(),
                path: path.clone(),
            }),
            Action::Counts,
        ],

        LiveEvent::CountsChanged(user_ids) if user_ids.iter().any(|id| subs.is_user(*id)) => vec![Action::Counts],

        LiveEvent::UnreadChanged { forum_id } if counts_unread_in(viewer, subs, *forum_id) => vec![Action::Unread],

        LiveEvent::ThreadRead {
            user_id,
            forum_id,
            thread_id,
        } if subs.is_user(*user_id) => subs
            .forum_topic(viewer, *forum_id)
            .map(|topic| {
                Action::Send(Frame::ThreadRead {
                    topic: topic.to_string(),
                    thread_id: *thread_id,
                })
            })
            .into_iter()
            .collect(),

        LiveEvent::AccessChanged { affected, .. } => {
            let affects_viewer = match (affected, viewer.user_id) {
                (Affected::Everyone, _) => true,
                (Affected::Users(ids), Some(user_id)) => ids.contains(&user_id),
                (Affected::Users(_), None) => false,
            };

            if affects_viewer {
                vec![Action::Close]
            } else {
                Vec::new()
            }
        }

        _ => Vec::new(),
    }
}

fn counts_unread_in(viewer: &Viewer, subs: &Subscriptions, forum_id: i64) -> bool {
    viewer.counts_unread && subs.user.is_some() && viewer.forum_ids.contains(&forum_id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LagAction {
    Resync,
    Close,
}

pub(crate) fn lag_action(access_seen: u64, current: u64) -> LagAction {
    if current > access_seen {
        LagAction::Close
    } else {
        LagAction::Resync
    }
}

pub(crate) fn revalidated_thread(subs: &Subscriptions, event: &LiveEvent) -> Option<i64> {
    match event {
        LiveEvent::ThreadChanged {
            thread_id,
            revalidate: true,
            ..
        } if subs.threads.contains(thread_id) => Some(*thread_id),
        _ => None,
    }
}

async fn may_read_thread(state: &AppState, ctx: &Ctx, thread_id: i64) -> bool {
    thread_queries::base_query(ctx)
        .thread_id(thread_id)
        .fetch_optional(&state.pool)
        .await
        .inspect_err(|e| tracing::error!(e = ?e, thread_id, "could not check thread visibility"))
        .is_ok_and(|thread| thread.is_some())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ClientFrame {
    Subscribe(String),
    Unsubscribe(String),
}

pub async fn socket(
    State(state): State<AppState>,
    ctx: Ctx,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let host_forum = if ctx.is_blog {
        ctx.current_forum.as_deref()
    } else {
        None
    };

    if !csrf::same_origin(&headers, csrf::expected_origin(&state, host_forum).as_deref()) {
        return StatusCode::FORBIDDEN.into_response();
    }

    let limit_key = ip_key(ip);

    let Some(slot) = state.live.try_connect_ip(&limit_key, MAX_CONNECTIONS_PER_IP) else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };

    match ws {
        Ok(ws) => ws
            .max_frame_size(MAX_FRAME_SIZE)
            .max_message_size(MAX_FRAME_SIZE)
            .on_upgrade(move |socket| run(state, ctx, limit_key, slot, socket)),
        Err(rejection) => rejection.into_response(),
    }
}

struct Connection {
    state: AppState,
    ctx: Ctx,
    viewer: Viewer,
    subs: Subscriptions,
    socket: WebSocket,
    pending: Option<PendingCounts>,
    cache: Option<CountsCache>,
    access_seen: u64,
    limit_key: String,
}

async fn sleep_until_pending(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

async fn run(state: AppState, ctx: Ctx, limit_key: String, _slot: ConnectionGuard, socket: WebSocket) {
    let mut events = state.live.subscribe();
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let mut awaiting_pong = false;

    let mut conn = Connection {
        viewer: Viewer::new(&ctx),
        subs: Subscriptions::default(),
        access_seen: ctx.access_generation,
        limit_key,
        state,
        ctx,
        socket,
        pending: None,
        cache: None,
    };

    if conn.state.live.access_generation() != conn.access_seen {
        let _ = conn.close().await;
        return;
    }

    let _presence = conn.viewer.user_id.map(|user_id| conn.state.live.connect(user_id));

    ping.tick().await;

    loop {
        let flow = tokio::select! {
            message = conn.socket.recv() => match message {
                Some(Ok(Message::Text(text))) => conn.handle_client(&text).await,

                Some(Ok(Message::Pong(_))) => {
                    awaiting_pong = false;
                    ControlFlow::Continue(())
                }

                Some(Ok(Message::Close(_)) | Err(_)) | None => ControlFlow::Break(()),
                Some(Ok(_)) => ControlFlow::Continue(()),
            },

            event = events.recv() => match event {
                Ok(event) => conn.deliver(&event).await,
                Err(RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "live connection lagged");
                    conn.on_lag().await
                }
                Err(RecvError::Closed) => ControlFlow::Break(()),
            },

            _ = sleep_until_pending(conn.pending.map(|p| p.deadline)) => conn.flush_counts().await,

            _ = ping.tick() => {
                if awaiting_pong {
                    ControlFlow::Break(())
                } else {
                    awaiting_pong = true;
                    conn.send_raw(Message::Ping(Bytes::new())).await
                }
            }
        };

        if flow.is_break() {
            break;
        }
    }
}

impl Connection {
    async fn handle_client(&mut self, text: &str) -> ControlFlow<()> {
        if self.state.limits.live_frames_ip.hit(&self.limit_key).await.is_err() {
            return self.close().await;
        }

        match serde_json::from_str::<ClientFrame>(text) {
            Ok(ClientFrame::Subscribe(topic)) => self.subscribe(&topic).await,
            Ok(ClientFrame::Unsubscribe(topic)) => {
                self.unsubscribe(&topic);
                ControlFlow::Continue(())
            }
            Err(_) => self.error(text, "invalid").await,
        }
    }

    async fn subscribe(&mut self, raw: &str) -> ControlFlow<()> {
        let Some(topic) = Topic::parse(raw) else {
            return self.error(raw, "invalid").await;
        };

        match topic {
            Topic::User(id) => {
                if self.viewer.user_id != Some(id) {
                    return self.error(raw, "forbidden").await;
                }

                self.subs.user = Some(id);
                self.pending = None;
                self.send(Frame::Subscribed { topic: raw.to_owned() }).await?;
                return self.refresh_counts(true, true).await;
            }

            Topic::AllForums => self.subs.forum = Some(topic),

            Topic::Forum(id) => {
                if !self.viewer.forum_ids.contains(&id) {
                    return self.error(raw, "forbidden").await;
                }

                self.subs.forum = Some(topic);
            }

            Topic::Thread(id) => {
                if !self.subs.threads.contains(&id) {
                    if self.subs.threads.len() >= MAX_THREADS {
                        return self.error(raw, "limit").await;
                    }

                    if !may_read_thread(&self.state, &self.ctx, id).await {
                        return self.error(raw, "forbidden").await;
                    }

                    self.subs.threads.push(id);
                }
            }
        }

        self.send(Frame::Subscribed { topic: raw.to_owned() }).await
    }

    fn unsubscribe(&mut self, raw: &str) {
        match Topic::parse(raw) {
            Some(Topic::User(_)) => {
                self.subs.user = None;
                self.pending = None;
                self.cache = None;
            }
            Some(topic @ (Topic::AllForums | Topic::Forum(_))) if self.subs.forum == Some(topic) => {
                self.subs.forum = None
            }
            Some(Topic::Thread(id)) => self.subs.threads.retain(|t| *t != id),
            _ => {}
        }
    }

    async fn deliver(&mut self, event: &LiveEvent) -> ControlFlow<()> {
        if let LiveEvent::AccessChanged { generation, .. } = event {
            self.access_seen = self.access_seen.max(*generation);
        }

        if let Some(id) = revalidated_thread(&self.subs, event) {
            self.revalidate_thread(id).await?;
        }

        for action in actions(&self.viewer, &self.subs, event) {
            match action {
                Action::Send(frame) => self.send(frame).await?,
                Action::Counts => self.mark_counts(true, true),
                Action::Unread => self.mark_counts(false, true),
                Action::Close => return self.close().await,
            }
        }

        ControlFlow::Continue(())
    }

    async fn on_lag(&mut self) -> ControlFlow<()> {
        if lag_action(self.access_seen, self.state.live.access_generation()) == LagAction::Close {
            return self.close().await;
        }

        for id in self.subs.threads.clone() {
            self.revalidate_thread(id).await?;
        }

        self.mark_counts(true, true);
        self.send(Frame::Resync).await
    }

    async fn revalidate_thread(&mut self, id: i64) -> ControlFlow<()> {
        if may_read_thread(&self.state, &self.ctx, id).await {
            return ControlFlow::Continue(());
        }

        self.subs.threads.retain(|t| *t != id);
        self.error(&Topic::Thread(id).to_string(), "forbidden").await
    }

    async fn close(&mut self) -> ControlFlow<()> {
        let _ = tokio::time::timeout(SEND_TIMEOUT, self.socket.send(Message::Close(None))).await;
        ControlFlow::Break(())
    }

    fn mark_counts(&mut self, infos: bool, unread: bool) {
        if self.subs.user.is_none() {
            return;
        }

        let delay = Duration::from_millis(rand::random_range(COUNTS_DELAY_MS));
        self.pending = Some(merge_pending(self.pending, Instant::now(), delay, infos, unread));
    }

    async fn flush_counts(&mut self) -> ControlFlow<()> {
        match self.pending.take() {
            Some(p) => self.refresh_counts(p.infos, p.unread).await,
            None => ControlFlow::Continue(()),
        }
    }

    async fn refresh_counts(&mut self, infos: bool, unread: bool) -> ControlFlow<()> {
        let Some(user_id) = self.subs.user else {
            return ControlFlow::Continue(());
        };

        let counts = match &self.cache {
            Some(cache) if !infos => cache.infos.clone(),
            _ => match accounts::count_infos(user_id, &self.state.pool).await {
                Ok(counts) => counts,
                Err(e) => {
                    tracing::error!(e = ?e, user_id, "could not count");
                    return ControlFlow::Continue(());
                }
            },
        };

        let user = self.state.session_user(user_id).await;

        let unread_count = match &self.cache {
            Some(cache) if !unread => cache.unread,
            _ => unread_messages(&self.state, user.as_deref(), &self.ctx.settings, &self.ctx.visible_forums).await,
        };

        let score = user.map_or(0, |u| u.score);
        let frame = views::counts(Topic::User(user_id).to_string(), &self.ctx.settings, &counts, unread_count, score);

        self.cache = Some(CountsCache {
            infos: counts,
            unread: unread_count,
        });

        self.send(frame).await
    }

    async fn error(&mut self, topic: &str, error: &'static str) -> ControlFlow<()> {
        self.send(Frame::Error {
            topic: topic.to_owned(),
            error,
        })
        .await
    }

    async fn send(&mut self, frame: Frame) -> ControlFlow<()> {
        match serde_json::to_string(&frame) {
            Ok(json) => self.send_raw(Message::Text(json.into())).await,
            Err(e) => {
                tracing::error!(e = ?e, "could not serialize live frame");
                ControlFlow::Continue(())
            }
        }
    }

    async fn send_raw(&mut self, message: Message) -> ControlFlow<()> {
        match tokio::time::timeout(SEND_TIMEOUT, self.socket.send(message)).await {
            Ok(Ok(())) => ControlFlow::Continue(()),
            Ok(Err(_)) | Err(_) => ControlFlow::Break(()),
        }
    }
}
