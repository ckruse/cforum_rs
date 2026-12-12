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

use askama::Template;
use askama_web::WebTemplate;
use axum::Extension;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{parse_instance, parse_mastodon};
use serde::Deserialize;
use url::Url;

use crate::csp::ExternalFormAction;
use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::robots;

const BLUESKY_COMPOSE: &str = "https://bsky.app/intent/compose";

#[derive(Debug, Default, Deserialize)]
pub struct ShareQuery {
    #[serde(default, deserialize_with = "detrim::option_string")]
    instance: Option<String>,
}

pub struct SharePage {
    pub title: String,
    pub subject: String,
    pub permalink: String,
    pub share_url: String,
    pub back_url: String,
    pub back_label: &'static str,
}

pub struct ProfileShare {
    host: String,
    url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "share.html.j2")]
pub struct ShareTpl {
    ctx: Ctx,
    page: SharePage,
    profile: Option<ProfileShare>,
    instance: String,
    bluesky_url: String,
    errors: FieldErrors,
}

impl ShareTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }
}

fn compose_url(base: &str, text: &str) -> Result<String, WebError> {
    Url::parse_with_params(base, &[("text", text)])
        .map(String::from)
        .map_err(|err| WebError::Internal(err.to_string()))
}

fn mastodon_url(host: &str, text: &str) -> Result<String, WebError> {
    compose_url(&format!("https://{host}/share"), text)
}

pub fn render(ctx: &Ctx, page: SharePage, query: ShareQuery) -> Result<Response, WebError> {
    let text = format!("{} {}", page.subject, page.permalink);
    let mut errors = FieldErrors::new();

    if let Some(input) = query.instance.as_deref() {
        match parse_instance(input) {
            Some(host) => return Ok(Redirect::to(&mastodon_url(&host, &text)?).into_response()),
            None => errors.add("instance", "Bitte geben Sie eine gültige Mastodon-Instanz an, z. B. mastodon.social."),
        }
    }

    let profile = if ctx.current_user.is_some() {
        match ctx.settings.mastodon.as_deref().and_then(parse_mastodon) {
            Some(account) => Some(ProfileShare {
                url: mastodon_url(&account.host, &text)?,
                host: account.host,
            }),
            None => None,
        }
    } else {
        None
    };

    let status = if errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };

    let tpl = ShareTpl {
        ctx: ctx.clone(),
        bluesky_url: compose_url(BLUESKY_COMPOSE, &text)?,
        instance: query.instance.unwrap_or_default(),
        page,
        profile,
        errors,
    };

    Ok((status, robots::NOINDEX_NOFOLLOW, Extension(ExternalFormAction), tpl).into_response())
}
