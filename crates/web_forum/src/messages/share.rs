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
use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Extension, debug_handler};
use cf_core::validations::FieldErrors;
use cf_domains::accounts::{parse_instance, parse_mastodon};
use cf_domains::{AppState, paths as domain_paths};
use cf_web_base::csp::ExternalFormAction;
use cf_web_base::message_targets::ShareTarget;
use serde::Deserialize;
use url::Url;

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::robots;

const BLUESKY_COMPOSE: &str = "https://bsky.app/intent/compose";

#[derive(Debug, Default, Deserialize)]
pub struct ShareQuery {
    #[serde(default, deserialize_with = "detrim::option_string")]
    instance: Option<String>,
}

pub struct ProfileShare {
    host: String,
    url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "messages/share.html.j2")]
pub struct ShareTpl {
    ctx: Ctx,
    title: String,
    subject: String,
    permalink: String,
    share_url: String,
    cancel_url: String,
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

fn permalink(target: &ShareTarget) -> String {
    let config = &target.ctx.config;

    let blog = if !target.ctx.is_blog {
        None
    } else if target.message().parent_id.is_none() {
        domain_paths::blog_article_url(config, &target.forum, &target.thread)
    } else {
        domain_paths::blog_comment_url(config, &target.forum, &target.thread, target.mid)
    };

    blog.unwrap_or_else(|| domain_paths::message_url(config, Some(&target.forum), &target.thread, target.mid))
}

#[debug_handler(state = AppState)]
pub async fn share(target: ShareTarget, Query(query): Query<ShareQuery>) -> Result<Response, WebError> {
    let message = target.message();
    let permalink = permalink(&target);
    let text = format!("{} {permalink}", message.subject);
    let mut errors = FieldErrors::new();

    if let Some(input) = query.instance.as_deref() {
        match parse_instance(input) {
            Some(host) => return Ok(Redirect::to(&mastodon_url(&host, &text)?).into_response()),
            None => errors.add("instance", "Bitte geben Sie eine gültige Mastodon-Instanz an, z. B. mastodon.social."),
        }
    }

    let ctx = &target.ctx;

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

    let page = ShareTpl {
        title: format!("Beitrag „{}“ von {} teilen", message.subject, message.author),
        subject: message.subject.clone(),
        share_url: target.action_url("share"),
        cancel_url: target.message_url(),
        bluesky_url: compose_url(BLUESKY_COMPOSE, &text)?,
        instance: query.instance.unwrap_or_default(),
        ctx: ctx.clone(),
        permalink,
        profile,
        errors,
    };

    Ok((status, robots::NOINDEX_NOFOLLOW, Extension(ExternalFormAction), page).into_response())
}
