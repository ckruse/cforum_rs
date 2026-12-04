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

use axum::http::Uri;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::config::Config;
use cf_core::validations::FieldErrors;
use cf_domains::paths;
use jiff::{SignedDuration, Timestamp};
use tower_cookies::cookie::SameSite;
use tower_cookies::{Cookie, Cookies};
use tower_sessions::Session;

use crate::error::WebError;

#[cfg(test)]
mod tests;

const SECOND: SignedDuration = SignedDuration::from_secs(1);
const HOUR: SignedDuration = SignedDuration::from_secs(60 * 60);

pub const EXPIRED_MESSAGE: &str = "Das Formular ist abgelaufen, bitte senden Sie es erneut ab.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormCheck {
    Valid,
    Expired,
    Rejected(&'static str),
}

pub struct FormTimer {
    name: &'static str,
    cookie: &'static str,
    url: fn(&Config) -> String,
    min_age: SignedDuration,
    max_age: SignedDuration,
}

pub const REGISTRATION: FormTimer = FormTimer {
    name: "registration",
    cookie: "cf_form_registration",
    url: paths::new_registration_url,
    min_age: SECOND.saturating_mul(3),
    max_age: HOUR.saturating_mul(4),
};

pub const RESEND_CONFIRMATION: FormTimer = FormTimer {
    name: "resend_confirmation",
    cookie: "cf_form_resend_confirmation",
    url: paths::resend_confirmation_url,
    min_age: SECOND,
    max_age: HOUR,
};

pub const PASSWORD_RESET: FormTimer = FormTimer {
    name: "password_reset",
    cookie: "cf_form_password_reset",
    url: paths::reset_password_url,
    min_age: SECOND,
    max_age: HOUR,
};

pub const NEW_THREAD: FormTimer = FormTimer {
    name: "new_thread",
    cookie: "cf_form_new_thread",
    url: all_new_thread_url,
    min_age: SECOND.saturating_mul(3),
    max_age: HOUR.saturating_mul(4),
};

pub const NEW_ANSWER: FormTimer = FormTimer {
    name: "new_answer",
    cookie: "cf_form_new_answer",
    url: paths::root_url,
    min_age: SECOND.saturating_mul(3),
    max_age: HOUR.saturating_mul(4),
};

pub const FLAG: FormTimer = FormTimer {
    name: "flag",
    cookie: "cf_form_flag",
    url: paths::root_url,
    min_age: SECOND.saturating_mul(3),
    max_age: HOUR.saturating_mul(4),
};

pub const NEW_MAIL: FormTimer = FormTimer {
    name: "new_mail",
    cookie: "cf_form_new_mail",
    url: paths::mails_url,
    min_age: SECOND.saturating_mul(3),
    max_age: HOUR.saturating_mul(4),
};

pub const EVENT_ATTENDEE: FormTimer = FormTimer {
    name: "event_attendee",
    cookie: "cf_form_event_attendee",
    url: paths::events_url,
    min_age: SECOND.saturating_mul(3),
    max_age: HOUR.saturating_mul(4),
};

fn all_new_thread_url(config: &Config) -> String {
    paths::new_thread_url(config, None)
}

pub fn expired_errors() -> FieldErrors {
    let mut errors = FieldErrors::new();
    errors.add("form", EXPIRED_MESSAGE);
    errors
}

impl FormTimer {
    pub fn url(&self, config: &Config) -> String {
        (self.url)(config)
    }

    pub fn log_rejection(&self, reason: &'static str, ip: IpAddr) {
        tracing::info!(form = self.name, reason, %ip, "spam rejected");
    }

    pub async fn expired(&self, session: &Session, config: &Config) -> Result<Response, WebError> {
        self.expired_at(session, &self.url(config)).await
    }

    pub async fn expired_at(&self, session: &Session, url: &str) -> Result<Response, WebError> {
        session.insert("flash", EXPIRED_MESSAGE).await?;
        Ok(Redirect::to(url).into_response())
    }

    pub fn start(&self, cookies: &Cookies, config: &Config) {
        self.start_at(cookies, config, &self.url(config));
    }

    pub fn start_at(&self, cookies: &Cookies, config: &Config, url: &str) {
        let path = url
            .parse::<Uri>()
            .map_or_else(|_| "/".to_owned(), |uri| uri.path().to_owned());

        let mut cookie = Cookie::build((self.cookie, Timestamp::now().as_second().to_string()))
            .path(path)
            .http_only(true)
            .same_site(SameSite::Lax)
            .secure(config.secure_cookies);

        if let Some(domain) = &config.cookie_domain {
            cookie = cookie.domain(domain.clone());
        }

        cookies.signed(&config.cookie_key).add(cookie.build());
    }

    pub fn check(&self, cookies: &Cookies, config: &Config) -> FormCheck {
        let started = cookies
            .signed(&config.cookie_key)
            .get(self.cookie)
            .and_then(|cookie| cookie.value().parse::<i64>().ok())
            .and_then(|secs| Timestamp::from_second(secs).ok());

        self.classify(started, Timestamp::now())
    }

    pub fn verify(&self, cookies: &Cookies, config: &Config, honeypot: &str, ip: IpAddr) -> FormCheck {
        let result = if honeypot.is_empty() {
            self.check(cookies, config)
        } else {
            FormCheck::Rejected("honeypot")
        };

        if let FormCheck::Rejected(reason) = result {
            self.log_rejection(reason, ip);
        }

        result
    }

    fn classify(&self, started: Option<Timestamp>, now: Timestamp) -> FormCheck {
        let Some(started) = started else {
            return FormCheck::Rejected("no_form_cookie");
        };

        let age = now.duration_since(started);

        if age < self.min_age {
            FormCheck::Rejected("too_fast")
        } else if age > self.max_age {
            FormCheck::Expired
        } else {
            FormCheck::Valid
        }
    }
}
