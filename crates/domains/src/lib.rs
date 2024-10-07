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
use crate::rate_limit::RateLimits;

pub mod abilities;
pub mod accounts;
pub mod badges;
pub mod forums;
pub mod groups;
pub mod mail;
pub mod rate_limit;

pub fn init() {
    accounts::init();
}

#[derive(Debug, Clone)]
pub struct AppState(Arc<Inner>);

#[derive(Debug)]
pub struct Inner {
    pub pool: PgPool,
    pub config: config::Config,
    forums: ArcSwap<Vec<Forum>>,
    pub users: Cache<i64, Arc<SessionUser>>,
    pub outbox: Outbox,
    pub limits: RateLimits,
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
        let forums = {
            let mut conn = pool.acquire().await?;
            forums::list_forums(&mut conn).await?
        };

        let forums = ArcSwap::from_pointee(forums);

        let outbox =
            Outbox::new(&config.mail).map_err(|e| CoreError::General(format!("error creating mail outbox: {e}")))?;

        Ok(Self(Arc::new(Inner {
            pool,
            config,
            forums,
            users: CacheBuilder::new(1000)
                .time_to_live(std::time::Duration::from_secs(30 * 60))
                .time_to_idle(std::time::Duration::from_secs(5 * 60))
                .build(),
            outbox,
            limits: RateLimits::new(),
        })))
    }

    pub fn forums(&self) -> Arc<Vec<Forum>> {
        self.forums.load_full()
    }

    pub async fn reload_forums(&self) -> Result<(), CoreError> {
        let forums = {
            let mut conn = self.pool.acquire().await?;
            forums::list_forums(&mut conn).await?
        };

        self.forums.store(Arc::new(forums));

        Ok(())
    }
}
