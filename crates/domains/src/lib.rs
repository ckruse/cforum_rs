use std::ops::Deref;
use std::sync::Arc;

use arc_swap::ArcSwap;
use cf_core::{CoreError, config};
use moka::future::{Cache, CacheBuilder};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::accounts::SessionUser;
use crate::forums::Forum;
use crate::mail::Outbox;
use crate::page_cache::PageCache;
use crate::rate_limit::RateLimits;
use crate::settings::{Options, PreloadedSettings};

pub mod abilities;
pub mod accounts;
pub mod badges;
pub mod forums;
pub mod groups;
pub mod mail;
pub mod messages;
pub mod notifications;
pub mod page_cache;
pub mod paths;
pub mod policies;
pub mod priv_messages;
pub mod rate_limit;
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
    pub config: config::Config,
    forums: ArcSwap<Vec<Arc<Forum>>>,
    settings: ArcSwap<PreloadedSettings>,
    pub users: Cache<i64, Arc<SessionUser>>,
    pub outbox: Outbox,
    pub limits: RateLimits,
    pub page_cache: PageCache,
}

impl Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    pub async fn new() -> Result<Self, CoreError> {
        let config = config::from_env()?;

        let pool = PgPoolOptions::new()
            .max_connections(config.max_db_connections)
            .connect(&config.db_url)
            .await?;

        Self::from_parts(pool, config).await
    }

    pub async fn from_parts(pool: PgPool, config: config::Config) -> Result<Self, CoreError> {
        let forums = forums::list_forums(&pool)
            .await?
            .into_iter()
            .map(Arc::new)
            .collect::<Vec<_>>();
        let settings = settings::load_settings(&pool).await?;

        let forums = ArcSwap::from_pointee(forums);
        let settings = ArcSwap::from_pointee(PreloadedSettings::new(settings));

        let outbox =
            Outbox::new(&config.mail).map_err(|e| CoreError::General(format!("error creating mail outbox: {e}")))?;

        let page_cache = PageCache::new(config.page_cache_dir.clone());

        Ok(Self(Arc::new(Inner {
            pool,
            config,
            forums,
            settings,
            users: CacheBuilder::new(1000)
                .time_to_live(std::time::Duration::from_secs(30 * 60))
                .time_to_idle(std::time::Duration::from_secs(5 * 60))
                .build(),
            outbox,
            limits: RateLimits::new(),
            page_cache,
        })))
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
        self.page_cache.invalidate_all().await;

        Ok(())
    }

    pub fn settings(&self, forum_id: Option<i64>) -> Arc<Options> {
        self.settings.load().get(forum_id)
    }

    pub async fn reload_settings(&self) -> Result<(), CoreError> {
        let settings = settings::load_settings(&self.pool).await?;
        self.settings.store(Arc::new(PreloadedSettings::new(settings)));
        self.page_cache.invalidate_all().await;

        Ok(())
    }
}
