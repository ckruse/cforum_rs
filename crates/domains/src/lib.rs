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

use arc_swap::ArcSwap;
use cf_core::{CoreError, config};
use jiff_sqlx::DateTime;
use moka::future::{Cache, CacheBuilder};
use moka::ops::compute::Op;
use sqlx::PgPool;

use crate::accounts::SessionUser;
use crate::effects::Effects;
use crate::forums::Forum;
use crate::live::{Affected, Live};
use crate::mail::Outbox;
use crate::page_cache::PageCache;
use crate::push::Push;
use crate::rate_limit::RateLimits;
use crate::search::sections::{self, SearchSection};
use crate::settings::{Options, PreloadedSettings};
use crate::threads::on_this_day::{self, OnThisDay, UntilMidnight};

pub mod abilities;
pub mod accounts;
pub mod admin;
pub mod advent;
pub mod articles;
pub mod auditing;
pub mod badges;
pub mod cites;
pub mod db_health;
pub mod effects;
pub mod events;
pub mod exports;
pub mod forums;
pub mod groups;
pub mod job_registry;
pub mod live;
pub mod mail;
pub mod maintenance;
pub mod media;
pub mod messages;
pub mod moderation_queue;
pub mod notifications;
pub mod page_cache;
pub mod pagination;
pub mod paths;
pub mod policies;
pub mod priv_messages;
pub mod profiles;
pub mod push;
pub mod rate_limit;
pub mod redirections;
pub mod reviews;
pub mod search;
pub mod settings;
pub mod slug;
pub mod tags;
pub mod threads;
pub mod visibility;

#[derive(Clone, Debug)]
pub struct CountResult {
    pub unread: i64,
    pub read: i64,
}

pub fn init() {
    accounts::init();
}

#[derive(Debug, Clone)]
pub struct AppState(Arc<Inner>);

#[derive(Debug)]
pub struct Inner {
    pub pool: PgPool,
    pub config: Arc<config::Config>,
    forums: ArcSwap<Vec<Arc<Forum>>>,
    settings: ArcSwap<PreloadedSettings>,
    search_sections: ArcSwap<Vec<Arc<SearchSection>>>,
    pub(crate) users: Cache<i64, Arc<SessionUser>>,
    pub(crate) on_this_day: Cache<(), Arc<OnThisDay>>,
    pub outbox: Outbox,
    pub limits: RateLimits,
    pub page_cache: PageCache,
    pub live: Live,
    pub push: Option<Push>,
}

impl Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    pub async fn from_parts(pool: PgPool, config: config::Config) -> Result<Self, CoreError> {
        let forums = forums::list_forums(&pool)
            .await?
            .into_iter()
            .map(Arc::new)
            .collect::<Vec<_>>();

        let search_sections = sections::list_sections(&pool)
            .await?
            .into_iter()
            .map(Arc::new)
            .collect::<Vec<_>>();

        let settings = settings::load_settings(&pool).await?;

        let forums = ArcSwap::from_pointee(forums);
        let settings = ArcSwap::from_pointee(PreloadedSettings::new(settings));
        let search_sections = ArcSwap::from_pointee(search_sections);

        let outbox =
            Outbox::new(&config.mail).map_err(|e| CoreError::General(format!("error creating mail outbox: {e}")))?;

        let page_cache = PageCache::new(config.page_cache_dir.clone());

        let push = config
            .push
            .as_ref()
            .map(Push::from_config)
            .transpose()
            .map_err(|e| CoreError::General(format!("error setting up web push: {e}")))?;

        Ok(Self(Arc::new(Inner {
            pool,
            config: Arc::new(config),
            forums,
            settings,
            search_sections,
            users: CacheBuilder::new(1000)
                .time_to_live(std::time::Duration::from_secs(30 * 60))
                .time_to_idle(std::time::Duration::from_secs(5 * 60))
                .build(),
            on_this_day: CacheBuilder::new(1).expire_after(UntilMidnight).build(),
            outbox,
            limits: RateLimits::new(),
            page_cache,
            live: Live::new(),
            push,
        })))
    }

    pub async fn session_user(&self, user_id: i64) -> Option<Arc<SessionUser>> {
        self.users
            .entry(user_id)
            .or_optionally_insert_with(async {
                accounts::get_session_user(user_id, &self.pool)
                    .await
                    .inspect_err(|e| tracing::error!(e = ?e, user_id, "could not load session user"))
                    .ok()
                    .flatten()
                    .map(Arc::new)
            })
            .await
            .map(|entry| entry.into_value())
    }

    pub async fn on_this_day(&self) -> Option<Arc<OnThisDay>> {
        self.on_this_day
            .try_get_with((), async {
                let forum_ids = on_this_day::public_forum_ids(&self.forums());
                on_this_day::compute(cf_core::time::today(), forum_ids, &self.pool)
                    .await
                    .map(Arc::new)
            })
            .await
            .inspect_err(|e| tracing::error!(e = ?e, "could not compute on this day"))
            .ok()
    }

    pub async fn cache_last_visit(&self, user_id: i64, last_visit: DateTime) {
        self.users
            .entry(user_id)
            .and_compute_with(|entry| async move {
                match entry {
                    Some(entry) => {
                        let mut user = Arc::unwrap_or_clone(entry.into_value());
                        user.last_visit = Some(last_visit);
                        Op::Put(Arc::new(user))
                    }

                    None => Op::Nop,
                }
            })
            .await;
    }

    pub fn forums(&self) -> Arc<Vec<Arc<Forum>>> {
        self.forums.load_full()
    }

    pub async fn reload_forums(&self) -> Result<(), CoreError> {
        let forums = forums::list_forums(&self.pool)
            .await?
            .into_iter()
            .map(Arc::new)
            .collect::<Vec<_>>();
        self.forums.store(Arc::new(forums));
        Effects::new()
            .all_pages()
            .access_changed(Affected::Everyone)
            .apply(self)
            .await;

        Ok(())
    }

    pub fn settings(&self, forum_id: Option<i64>) -> Arc<Options> {
        self.settings.load().get(forum_id)
    }

    pub fn preloaded_settings(&self) -> Arc<PreloadedSettings> {
        self.settings.load_full()
    }

    pub async fn reload_settings(&self) -> Result<(), CoreError> {
        let settings = settings::load_settings(&self.pool).await?;
        self.settings.store(Arc::new(PreloadedSettings::new(settings)));
        Effects::new()
            .all_pages()
            .access_changed(Affected::Everyone)
            .apply(self)
            .await;

        Ok(())
    }

    pub fn search_sections(&self) -> Arc<Vec<Arc<SearchSection>>> {
        self.search_sections.load_full()
    }

    pub async fn reload_search_sections(&self) -> Result<(), CoreError> {
        let sections = sections::list_sections(&self.pool)
            .await?
            .into_iter()
            .map(Arc::new)
            .collect::<Vec<_>>();
        self.search_sections.store(Arc::new(sections));
        Effects::new().all_pages().apply(self).await;

        Ok(())
    }
}
