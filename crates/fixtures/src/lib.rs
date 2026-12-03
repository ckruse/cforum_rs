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

use std::sync::atomic::{AtomicU64, Ordering};

use cf_core::config::{Config, MailConfig, MailTransport};
use cf_domains::AppState;
use cf_jobs::{Job, JobStatus, Model};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::{DateTime, ToSqlx};
use sqlx::PgPool;
use tower_cookies::cookie;

mod accounts;
mod advent;
mod auditing;
mod badges;
mod cites;
mod events;
mod forums;
mod groups;
mod media;
mod messages;
mod moderation_queue;
mod notifications;
mod priv_messages;
mod push_subscriptions;
mod redirections;
mod requests;
mod search;
mod settings;
mod tags;
mod threads;
mod votes;

pub use accounts::UserBuilder;
pub use advent::AdventDayBuilder;
pub use auditing::AuditEntryBuilder;
pub use badges::{BadgeBuilder, BadgeGroupBuilder, BadgeUserBuilder};
pub use cites::{CiteBuilder, CiteVoteBuilder};
pub use events::{AttendeeBuilder, EventBuilder};
pub use forums::ForumBuilder;
pub use groups::{GroupBuilder, GroupUserBuilder, PermissionBuilder};
pub use media::{MediumBuilder, MessageMediumBuilder};
pub use messages::{
    InterestingMessageBuilder, MessageBuilder, MessageVersionBuilder, ReadMessageBuilder, SubscriptionBuilder,
};
pub use moderation_queue::ModerationQueueEntryBuilder;
pub use notifications::NotificationBuilder;
pub use priv_messages::PrivMessageBuilder;
pub use push_subscriptions::{PushSubscriptionBuilder, TEST_AUTH, TEST_P256DH};
pub use redirections::RedirectionBuilder;
pub use requests::{TestRequest, get, head, options, post};
pub use search::{SearchDocumentBuilder, SearchSectionBuilder};
pub use settings::{OptionsBuilder, SettingsBuilder};
pub use tags::{MessageTagBuilder, TagBuilder, TagSynonymBuilder};
pub use threads::{InvisibleThreadBuilder, OpenedClosedThreadBuilder, ThreadBuilder};
pub use votes::{ScoreBuilder, VoteBuilder};

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn now() -> DateTime {
    Timestamp::now().to_zoned_datetime(TimeZone::UTC).datetime().into()
}

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

pub fn config() -> Config {
    Config {
        db_url: String::new(),
        max_db_connections: 1,
        bind: "127.0.0.1:0".parse().unwrap(),
        secure_cookies: false,
        cookie_domain: None,
        base_url: "http://localhost:4001".to_owned(),
        static_dir: "./static".into(),
        uploads_dir: "./uploads".into(),
        media_dir: std::env::temp_dir().join(format!("cf-test-media-{}-{}", std::process::id(), next_id())),
        avatar_url: "/uploads/users/avatars".to_owned(),
        thumbnail_url: "/uploads/thumbnails".to_owned(),
        avatar_dir: std::env::temp_dir().join(format!("cf-test-avatars-{}-{}", std::process::id(), next_id())),
        thumbnail_dir: std::env::temp_dir().join(format!("cf-test-thumbnails-{}-{}", std::process::id(), next_id())),
        cookie_key: cookie::Key::from(&[0; 64]),
        mail: MailConfig {
            sender: "forum@example.org".to_owned(),
            transport: MailTransport::Memory,
        },
        trusted_proxies: vec![],
        page_cache_dir: std::env::temp_dir().join(format!("cf-test-page-cache-{}-{}", std::process::id(), next_id())),
        csp_img_sources: vec!["https://*.selfhtml.org".to_owned()],
        appsignal_frontend_key: None,
        push: None,
    }
}

pub fn push_config() -> cf_core::config::PushConfig {
    cf_core::config::PushConfig {
        vapid_private_key: cf_domains::push::generate_keys().private_key,
        vapid_subject: "mailto:forum@example.org".to_owned(),
    }
}

pub async fn push_app_state(pool: PgPool) -> AppState {
    let mut config = config();
    config.push = Some(push_config());

    AppState::from_parts(pool, config)
        .await
        .expect("failed to create app state")
}

pub async fn app_state(pool: PgPool) -> AppState {
    AppState::from_parts(pool, config())
        .await
        .expect("failed to create app state")
}

pub fn job_model<J: Job>() -> Model {
    let now = Timestamp::now().to_sqlx();

    Model {
        id: 1,
        job_name: J::NAME.to_owned(),
        queue: J::QUEUE.to_owned(),
        payload: serde_json::Value::Null,
        status: JobStatus::Running,
        attempts: 1,
        max_attempts: 5,
        run_at: now,
        started_at: Some(now),
        errors: Vec::new(),
        finished_at: None,
        dedup_key: None,
        inserted_at: now,
        updated_at: now,
    }
}
