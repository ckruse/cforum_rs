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

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::Multipart;
use axum::extract::multipart::MultipartError;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::time;
use cf_domains::AppState;
use cf_domains::forums::Forum;
use cf_domains::messages::Message;
use cf_domains::policies::{CreateThread, Policy};
use cf_domains::rate_limit::{RateLimiter, ip_key};
use cf_domains::threads::Thread;
use jiff::Timestamp;
use jiff_sqlx::DateTime;
use serde::Deserialize;
use serde_json::json;
use tower_sessions::Session;
use url::Url;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::paths;
use crate::url_flags::UrlFlags;

pub mod date_params;

#[cfg(test)]
mod tests;

const FALLBACK_DATE_FORMAT: &str = "%d.%m.%Y %H:%M";
const SAME_DAY_FORMAT: &str = "%H:%M";
const PAGINATION_DISTANCE: i64 = 3;

pub const DEFAULT_MAX_TAGS: i64 = 3;

pub const MONTH_NAMES: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

pub fn thread_forum<'a>(ctx: &'a Ctx, thread: &Thread) -> Option<&'a Forum> {
    ctx.visible_forums
        .iter()
        .map(Arc::as_ref)
        .find(|f| f.forum_id == thread.forum_id)
}

pub fn web_url(url: &str) -> Option<&str> {
    let url = url.trim();

    match Url::parse(url) {
        Ok(parsed) if matches!(parsed.scheme(), "http" | "https") => Some(url),
        _ => None,
    }
}

pub async fn hit_post_limit(state: &AppState, ctx: &Ctx, ip: IpAddr) -> Result<(), Duration> {
    hit_limit(ctx, ip, &state.limits.post_user, &state.limits.post_ip).await
}

pub async fn hit_flag_limit(state: &AppState, ctx: &Ctx, ip: IpAddr) -> Result<(), Duration> {
    hit_limit(ctx, ip, &state.limits.flag_user, &state.limits.flag_ip).await
}

async fn hit_limit(ctx: &Ctx, ip: IpAddr, by_user: &RateLimiter, by_ip: &RateLimiter) -> Result<(), Duration> {
    match ctx.current_user.as_deref() {
        Some(_) if !ctx.moderated_forums.is_empty() => Ok(()),
        Some(user) => by_user.hit(&user.user_id.to_string()).await,
        None => by_ip.hit(&ip_key(ip)).await,
    }
}

pub fn redirect(status: StatusCode, url: &str) -> Response {
    (status, [(header::LOCATION, url)]).into_response()
}

pub fn redirect_to_message(ctx: &Ctx, thread: &Thread, message_id: i64, status: StatusCode) -> Response {
    let url = paths::message_url(ctx, thread_forum(ctx, thread), thread, message_id);

    redirect(status, &url)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink {
    pub label: String,
    pub short: Option<&'static str>,
    pub url: Option<String>,
    pub current: bool,
}

impl PageLink {
    fn new(label: &str, short: &'static str, url: Option<String>) -> Self {
        Self {
            label: label.to_owned(),
            short: Some(short),
            url,
            current: false,
        }
    }

    fn gap() -> Self {
        Self {
            label: "…".to_owned(),
            short: None,
            url: None,
            current: false,
        }
    }
}

pub fn page_url(base_url: &str, flags: &UrlFlags, params: &[(&str, Option<&str>)], page: i64) -> String {
    let page_param = page.to_string();
    let mut params = params.to_vec();

    if page > 1 {
        params.push(("p", Some(page_param.as_str())));
    } else {
        params.push(("p", None));
    }

    paths::with_params(base_url, flags, &params)
}

pub fn pagination(
    page: i64,
    pages: i64,
    base_url: &str,
    flags: &UrlFlags,
    params: &[(&str, Option<&str>)],
) -> Vec<PageLink> {
    if pages <= 1 {
        return vec![];
    }

    let page = page.clamp(1, pages);
    let start = (page - PAGINATION_DISTANCE).max(1);
    let end = (page + PAGINATION_DISTANCE).min(pages);

    let mut links = vec![
        PageLink::new("erste Seite", "«", nav_url(base_url, flags, params, page, 1)),
        PageLink::new("eine Seite zurück", "‹", nav_url(base_url, flags, params, page, (page - 1).max(1))),
    ];

    if start > 1 {
        links.push(PageLink::gap());
    }

    for target in start..=end {
        links.push(PageLink {
            label: target.to_string(),
            short: None,
            url: Some(page_url(base_url, flags, params, target)),
            current: target == page,
        });
    }

    if end < pages {
        links.push(PageLink::gap());
    }

    links.push(PageLink::new("eine Seite vor", "›", nav_url(base_url, flags, params, page, (page + 1).min(pages))));
    links.push(PageLink::new("letzte Seite", "»", nav_url(base_url, flags, params, page, pages)));

    links
}

pub fn page_suffix(links: &[PageLink]) -> String {
    match links.iter().find(|link| link.current) {
        Some(link) if link.label != "1" => format!(" – Seite {}", link.label),
        _ => String::new(),
    }
}

fn nav_url(
    base_url: &str,
    flags: &UrlFlags,
    params: &[(&str, Option<&str>)],
    page: i64,
    target: i64,
) -> Option<String> {
    if target == page {
        return None;
    }

    Some(page_url(base_url, flags, params, target))
}

pub fn message_url(ctx: &Ctx, thread: &Thread, message: &Message) -> String {
    paths::message_url(ctx, thread_forum(ctx, thread), thread, message.message_id)
}

pub fn posting_date(ctx: &Ctx, value: &DateTime) -> String {
    format_posting_date(value, ctx.settings.date_format_index.as_deref(), Timestamp::now())
}

pub fn posting_date_post(ctx: &Ctx, value: &DateTime) -> String {
    format_date(value, ctx.settings.date_format_post.as_deref())
}

pub fn format_date(value: &DateTime, format: Option<&str>) -> String {
    let zoned = time::local(value);

    jiff::fmt::strtime::format(get_date_format(format), &zoned)
        .or_else(|_| jiff::fmt::strtime::format(FALLBACK_DATE_FORMAT, &zoned))
        .unwrap_or_default()
}

fn get_date_format(format: Option<&str>) -> &str {
    let Some(f) = format else {
        return FALLBACK_DATE_FORMAT;
    };

    if f.is_empty() {
        return FALLBACK_DATE_FORMAT;
    }

    f
}

pub fn format_posting_date(value: &DateTime, format: Option<&str>, now: Timestamp) -> String {
    let zoned = time::local(value);
    let format = if zoned.date() == now.to_zoned_datetime(time::forum_tz()).date() {
        SAME_DAY_FORMAT
    } else {
        get_date_format(format)
    };

    jiff::fmt::strtime::format(format, &zoned)
        .or_else(|_| jiff::fmt::strtime::format(FALLBACK_DATE_FORMAT, &zoned))
        .unwrap_or_default()
}

pub fn iso_datetime(value: &DateTime) -> String {
    time::utc(value).timestamp().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn relative_time(value: &DateTime) -> String {
    relative_time_at(value, Timestamp::now())
}

pub fn relative_time_at(value: &DateTime, now: Timestamp) -> String {
    let seconds = (now.as_second() - time::utc(value).timestamp().as_second()).max(0);
    let minutes = (seconds + 30) / 60;
    let per = |unit: i64| (minutes + unit / 2) / unit;

    match minutes {
        0..=1 => match seconds {
            0..=4 => "weniger als fünf Sekunden".to_owned(),
            5..=9 => "weniger als zehn Sekunden".to_owned(),
            10..=19 => "weniger als 20 Sekunden".to_owned(),
            20..=39 => "einer halben Minute".to_owned(),
            40..=59 => "weniger als einer Minute".to_owned(),
            _ => "etwa einer Minute".to_owned(),
        },
        2..=44 => format!("weniger als {} Minuten", ((minutes + 5) / 5 * 5).max(5)),
        45..=89 => "etwa einer Stunde".to_owned(),
        90..=1439 => format!("etwa {} Stunden", per(60)),
        1440..=2519 => "einem Tag".to_owned(),
        2520..=43_199 => format!("{} Tagen", per(1440)),
        43_200..=86_399 => "etwa einem Monat".to_owned(),
        86_400..=525_599 => format!("{} Monaten", per(43_200)),
        525_600..=1_051_199 => "einem Jahr".to_owned(),
        _ => format!("{} Jahren", per(525_600)),
    }
}

pub fn number<T: Copy + Into<i64>>(value: &T) -> String {
    let value: i64 = (*value).into();
    let digits = value.unsigned_abs().to_string();
    let mut result = String::with_capacity(digits.len() + digits.len() / 3 + 1);

    if value < 0 {
        result.push('-');
    }

    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push('.');
        }

        result.push(c);
    }

    result
}

const UNIT_SPACE: char = '\u{202F}';

fn decimal(value: f64, places: usize) -> String {
    format!("{value:.places$}").replace('.', ",")
}

pub fn byte_size(bytes: i64) -> String {
    const UNITS: [&str; 5] = ["kB", "MB", "GB", "TB", "PB"];

    if bytes.abs() < 1024 {
        return format!("{bytes}{UNIT_SPACE}B");
    }

    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;

    while value.abs() >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }

    format!("{}{UNIT_SPACE}{}", decimal(value, 1), UNITS[unit])
}

pub fn percent(ratio: f64) -> String {
    format!("{}{UNIT_SPACE}%", decimal(ratio * 100.0, 1))
}

pub fn milliseconds(ms: f64) -> String {
    if ms < 10.0 {
        format!("{}{UNIT_SPACE}ms", decimal(ms, 2))
    } else if ms < 1000.0 {
        format!("{}{UNIT_SPACE}ms", decimal(ms, 1))
    } else if ms < 60_000.0 {
        format!("{}{UNIT_SPACE}s", decimal(ms / 1000.0, 1))
    } else if ms < 3_600_000.0 {
        format!("{}{UNIT_SPACE}min", decimal(ms / 60_000.0, 1))
    } else {
        format!("{}{UNIT_SPACE}h", decimal(ms / 3_600_000.0, 1))
    }
}

pub fn replies(count: usize) -> String {
    match count {
        0 => "keine Antworten".to_owned(),
        1 => "1 Antwort".to_owned(),
        n => format!("{} Antworten", number(&(n as i64))),
    }
}

pub fn unread_messages(count: &i64) -> String {
    match count {
        1 => "1 ungelesene Nachricht".to_owned(),
        n => format!("{} ungelesene Nachrichten", number(n)),
    }
}

pub fn threads(count: &i64) -> String {
    match count {
        1 => "1 Thread".to_owned(),
        n => format!("{} Threads", number(n)),
    }
}

pub fn writable_forums(ctx: &Ctx) -> Vec<Arc<Forum>> {
    ctx.visible_forums
        .iter()
        .filter(|forum| CreateThread::new(ctx.actor(), forum).allowed())
        .cloned()
        .collect()
}

pub fn json_message(message: &str) -> Response {
    ([(header::CACHE_CONTROL, "private, no-cache")], Json(json!({ "message": message }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct ConfirmInput {
    #[serde(default)]
    confirmed: Option<String>,
}

impl ConfirmInput {
    pub fn confirmed(&self) -> bool {
        self.confirmed.as_deref() == Some("1")
    }
}

pub fn wants_json(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| value.contains("application/json"))
}

pub async fn flash_or_json(
    session: &Session,
    headers: &HeaderMap,
    flash: &str,
    url: &str,
) -> Result<Response, WebError> {
    if wants_json(headers) {
        return Ok(json_message(flash));
    }

    session.insert("flash", flash).await?;

    Ok(Redirect::to(url).into_response())
}

pub fn is_js_fetch(headers: &HeaderMap) -> bool {
    headers
        .get("sec-fetch-dest")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|dest| dest != "document")
}

pub enum ReadError {
    TooLarge,
    Multipart(MultipartError),
}

pub async fn read_upload(
    multipart: &mut Multipart,
    name: &str,
    limit: usize,
) -> Result<Option<(Vec<u8>, Option<String>)>, ReadError> {
    while let Some(mut field) = multipart.next_field().await.map_err(ReadError::Multipart)? {
        if field.name() != Some(name) {
            continue;
        }

        let orig_name = field.file_name().map(str::to_owned);
        let mut bytes = Vec::new();

        while let Some(chunk) = field.chunk().await.map_err(ReadError::Multipart)? {
            if bytes.len() + chunk.len() > limit {
                return Err(ReadError::TooLarge);
            }

            bytes.extend_from_slice(&chunk);
        }

        return Ok(Some((bytes, orig_name)));
    }

    Ok(None)
}
