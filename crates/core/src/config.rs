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

use std::env;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use tower_cookies::cookie;
use url::{Position, Url};

#[derive(Clone, Debug)]
pub enum MailTransport {
    Smtp(SmtpConfig),
    File(PathBuf),
    Memory,
}

#[derive(Clone, Debug, Copy)]
pub enum SmtpTls {
    StartTls,
    Tls,
    None,
}

#[derive(Clone)]
pub struct SmtpConfig {
    pub server: String,
    pub port: u16,
    pub tls: SmtpTls,
    pub username: Option<String>,
    pub password: Option<String>,
}

impl std::fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("server", &self.server)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct MailConfig {
    pub sender: String,
    pub transport: MailTransport,
}

#[derive(Clone)]
pub struct PushConfig {
    pub vapid_private_key: String,
    pub vapid_subject: String,
}

impl std::fmt::Debug for PushConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushConfig")
            .field("vapid_subject", &self.vapid_subject)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct Config {
    pub db_url: String,
    pub max_db_connections: u32,
    pub bind: SocketAddr,
    pub secure_cookies: bool,
    pub cookie_domain: Option<String>,
    pub base_url: Url,
    pub avatar_url: String,
    pub thumbnail_url: String,
    pub static_dir: PathBuf,
    pub uploads_dir: PathBuf,
    pub media_dir: PathBuf,
    pub avatar_dir: PathBuf,
    pub thumbnail_dir: PathBuf,
    pub cookie_key: cookie::Key,

    pub mail: MailConfig,

    pub trusted_proxies: Vec<IpAddr>,

    pub page_cache_dir: PathBuf,

    pub csp_img_sources: Vec<String>,

    pub appsignal_frontend_key: Option<String>,

    pub push: Option<PushConfig>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("max_db_connections", &self.max_db_connections)
            .field("bind", &self.bind)
            .field("secure_cookies", &self.secure_cookies)
            .field("cookie_domain", &self.cookie_domain)
            .field("base_url", &self.base_url)
            .field("avatar_url", &self.avatar_url)
            .field("thumbnail_url", &self.thumbnail_url)
            .field("static_dir", &self.static_dir)
            .field("uploads_dir", &self.uploads_dir)
            .field("media_dir", &self.media_dir)
            .field("avatar_dir", &self.avatar_dir)
            .field("thumbnail_dir", &self.thumbnail_dir)
            .field("cookie_key", &self.cookie_key)
            .field("mail", &self.mail)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("page_cache_dir", &self.page_cache_dir)
            .field("csp_img_sources", &self.csp_img_sources)
            .field("appsignal_frontend_key", &self.appsignal_frontend_key)
            .field("push", &self.push)
            .finish_non_exhaustive()
    }
}

#[derive(thiserror::Error, Debug)]
pub enum ConfigError {
    #[error("could not parse port: {0}")]
    Port(std::num::ParseIntError),

    #[error("could not parse listener: {0}")]
    ListenerError(std::net::AddrParseError),

    #[error("could not parse max db connections: {0}")]
    MaxConnections(std::num::ParseIntError),

    #[error("could not parse SECURE_COOKIES: {0}")]
    SecureCookies(std::str::ParseBoolError),

    #[error("could not parse BASE_URL: {0}")]
    BaseUrl(url::ParseError),

    #[error("could not parse TRUSTED_PROXIES entry {0:?}: {1}")]
    TrustedProxies(String, std::net::AddrParseError),

    #[error("COOKIE_KEY is not set")]
    CookieKeyMissing,

    #[error("invalid COOKIE_KEY: {0}")]
    CookieKey(cookie::KeyError),

    #[error("SMTP_HOST is not set")]
    SmtpHostMissing,

    #[error("could not parse SMTP_PORT: {0}")]
    SmtpPort(std::num::ParseIntError),
}

fn parse_trusted_proxies(value: &str) -> Result<Vec<IpAddr>, ConfigError> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .parse::<IpAddr>()
                .map(|ip| ip.to_canonical())
                .map_err(|e| ConfigError::TrustedProxies(entry.to_owned(), e))
        })
        .collect()
}

pub fn from_env() -> Result<Config, ConfigError> {
    let port = env::var("PORT")
        .unwrap_or_else(|_| "4001".to_owned())
        .parse::<u16>()
        .map_err(ConfigError::Port)?;

    let host = env::var("HOST").unwrap_or_else(|_| "localhost".into());

    let max_db_connections = env::var("MAX_DB_CONNECTIONS")
        .unwrap_or_else(|_| "40".to_owned())
        .parse::<u32>()
        .map_err(ConfigError::MaxConnections)?;

    let base_url = Url::parse(&env::var("BASE_URL").unwrap_or_else(|_| format!("http://{host}:{port}")))
        .map_err(ConfigError::BaseUrl)?;
    let cookie_key = env::var("COOKIE_KEY").map_err(|_| ConfigError::CookieKeyMissing)?;
    let cookie_key = cookie::Key::try_from(cookie_key.as_bytes()).map_err(ConfigError::CookieKey)?;

    let mail = MailConfig {
        sender: env::var("MAIL_SENDER").unwrap_or_else(|_| "forum@selfhtml.org".to_owned()),
        transport: match env::var("MAIL_TRANSPORT").ok().as_deref() {
            Some("smtp") => MailTransport::Smtp(SmtpConfig::from_env()?),

            Some("file") => MailTransport::File(
                env::var("MAIL_DIRECTORY")
                    .unwrap_or_else(|_| "./mails/".to_owned())
                    .into(),
            ),

            _ => MailTransport::Memory,
        },
    };

    let trusted_proxies =
        parse_trusted_proxies(&env::var("TRUSTED_PROXIES").unwrap_or_else(|_| "127.0.0.1,::1".to_owned()))?;

    let uploads_dir = env::var_os("UPLOADS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "./uploads".into());

    Ok(Config {
        db_url: env::var("DATABASE_URL")
            .ok()
            .unwrap_or_else(|| "postgresql://localhost/cforum_dev".to_owned()),
        max_db_connections,
        bind: format!("{}:{port}", env::var("LISTEN").unwrap_or_else(|_| "127.0.0.1".into()))
            .parse()
            .map_err(ConfigError::ListenerError)?,
        secure_cookies: env::var("SECURE_COOKIES")
            .ok()
            .map(|s| s.parse())
            .transpose()
            .map_err(ConfigError::SecureCookies)?
            .unwrap_or(base_url.scheme() == "https"),
        cookie_domain: env::var("COOKIE_DOMAIN").ok().filter(|s| !s.is_empty()),
        base_url,
        avatar_url: env::var("AVATAR_URL").unwrap_or_else(|_| "/uploads/users/avatars".to_owned()),
        thumbnail_url: env::var("THUMBNAIL_URL").unwrap_or_else(|_| "/uploads/thumbnails".to_owned()),
        static_dir: env::var_os("STATIC_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "./static".into()),
        media_dir: env::var_os("MEDIA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| uploads_dir.join("pictures")),
        avatar_dir: env::var_os("AVATAR_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| uploads_dir.join("users/avatars")),
        thumbnail_dir: env::var_os("THUMBNAIL_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| uploads_dir.join("thumbnails")),
        uploads_dir,
        cookie_key,
        page_cache_dir: env::var_os("PAGE_CACHE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "./cache/pages".into()),
        csp_img_sources: env::var("CSP_IMG_SOURCES")
            .unwrap_or_else(|_| "https://*.selfhtml.org".to_owned())
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        appsignal_frontend_key: env::var("APPSIGNAL_FRONTEND_KEY").ok().filter(|s| !s.is_empty()),
        push: push_from_env(&mail.sender),
        mail,
        trusted_proxies,
    })
}

fn push_from_env(sender: &str) -> Option<PushConfig> {
    let vapid_private_key = env::var("VAPID_PRIVATE_KEY").ok().filter(|s| !s.is_empty())?;
    let vapid_subject = env::var("VAPID_SUBJECT")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("mailto:{sender}"));

    Some(PushConfig {
        vapid_private_key,
        vapid_subject,
    })
}

impl Config {
    pub fn origin(&self) -> &str {
        &self.base_url[..Position::BeforePath]
    }

    pub fn host(&self) -> &str {
        &self.base_url[Position::BeforeHost..Position::BeforePath]
    }

    pub fn scheme(&self) -> &str {
        self.base_url.scheme()
    }

    pub fn origin_for_host(&self, host: &str) -> String {
        format!("{}://{host}", self.scheme())
    }
}

impl SmtpConfig {
    fn from_env() -> Result<Self, ConfigError> {
        let tls = match env::var("SMTP_TLS").ok().as_deref() {
            Some("starttls") => SmtpTls::StartTls,
            Some("tls") => SmtpTls::Tls,
            _ => SmtpTls::None,
        };

        Ok(Self {
            server: env::var("SMTP_HOST").map_err(|_| ConfigError::SmtpHostMissing)?,
            port: env::var("SMTP_PORT")
                .unwrap_or_else(|_| "25".to_owned())
                .parse::<u16>()
                .map_err(ConfigError::SmtpPort)?,
            tls,
            username: env::var("SMTP_USER").ok(),
            password: env::var("SMTP_PASSWORD").ok(),
        })
    }
}
