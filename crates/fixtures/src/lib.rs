use std::sync::atomic::{AtomicU64, Ordering};

use cf_core::config::{Config, MailConfig, MailTransport};
use cf_domains::AppState;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use jiff_sqlx::DateTime;
use sqlx::PgPool;
use tower_cookies::cookie;

mod accounts;
mod badges;
mod forums;
mod groups;
mod requests;

pub use accounts::UserBuilder;
pub use badges::{BadgeBuilder, BadgeUserBuilder};
pub use forums::ForumBuilder;
pub use groups::{GroupBuilder, GroupUserBuilder, PermissionBuilder};
pub use requests::{TestRequest, get, head, options, post};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn now() -> DateTime {
    Timestamp::now().to_zoned(TimeZone::UTC).datetime().into()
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
        blog_base_url: "http://blog.localhost:4001".to_owned(),
        static_dir: "./static".into(),
        cookie_key: cookie::Key::from(&[0; 64]),
        mail: MailConfig {
            sender: "forum@example.org".to_owned(),
            transport: MailTransport::Memory,
        },
    }
}

pub async fn app_state(pool: PgPool) -> AppState {
    AppState::from_parts(pool, config())
        .await
        .expect("failed to create app state")
}
