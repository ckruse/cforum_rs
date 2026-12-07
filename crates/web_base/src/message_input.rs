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

use cf_core::text::normalize_name;
use cf_domains::messages::create::NewMessage;
use cf_domains::messages::{Message, MessageFormat, composition};
use serde::Deserialize;
use tower_cookies::Cookies;

use crate::identity::{AUTHOR_COOKIE, EMAIL_COOKIE, HOMEPAGE_COOKIE};
use crate::middlewares::context::Ctx;
use crate::views::message::markdown_config;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MessageInput {
    #[serde(deserialize_with = "detrim::string")]
    pub subject: String,
    #[serde(deserialize_with = "detrim::string")]
    pub author: String,
    #[serde(deserialize_with = "detrim::string")]
    pub email: String,
    #[serde(deserialize_with = "detrim::string")]
    pub homepage: String,
    #[serde(deserialize_with = "detrim::string")]
    pub problematic_site: String,
    pub content: String,
    pub tags: Vec<String>,
    #[serde(deserialize_with = "cf_core::serde_tools::option_string_number::deserialize")]
    pub forum_id: Option<i64>,
    pub save_identity: bool,
    pub delete_previous_versions: bool,
    #[serde(with = "cf_core::serde_tools::yes_no")]
    pub preview: bool,
    pub website: String,
}

impl MessageInput {
    pub fn from_env(ctx: &Ctx, cookies: &Cookies) -> Self {
        Self {
            author: author(ctx, cookies),
            email: ctx
                .settings
                .email
                .clone()
                .or_else(|| cookie_value(cookies, EMAIL_COOKIE))
                .unwrap_or_default(),
            homepage: ctx
                .settings
                .url
                .clone()
                .or_else(|| cookie_value(cookies, HOMEPAGE_COOKIE))
                .unwrap_or_default(),
            content: composition::compose(&ctx.settings, None, ""),
            subject: String::new(),
            problematic_site: String::new(),
            tags: Vec::new(),
            forum_id: None,
            save_identity: false,
            delete_previous_versions: false,
            preview: false,
            website: String::new(),
        }
    }

    pub fn for_answer(ctx: &Ctx, cookies: &Cookies, parent: &Message, with_quote: bool) -> Self {
        let quoted = if with_quote {
            composition::quote(&ctx.settings, &markdown_content(ctx, parent))
        } else {
            String::new()
        };

        Self {
            subject: parent.subject.clone(),
            problematic_site: parent.problematic_site.clone().unwrap_or_default(),
            tags: parent.tags.iter().map(|tag| tag.tag_name.clone()).collect(),
            content: composition::compose(&ctx.settings, Some(&parent.author), &quoted),
            ..Self::from_env(ctx, cookies)
        }
    }

    pub fn for_edit(ctx: &Ctx, message: &Message) -> Self {
        Self {
            subject: message.subject.clone(),
            author: message.author.clone(),
            email: message.email.clone().unwrap_or_default(),
            homepage: message.homepage.clone().unwrap_or_default(),
            problematic_site: message.problematic_site.clone().unwrap_or_default(),
            tags: message.tags.iter().map(|tag| tag.tag_name.clone()).collect(),
            content: markdown_content(ctx, message),
            forum_id: None,
            save_identity: false,
            delete_previous_versions: false,
            preview: false,
            website: String::new(),
        }
    }

    pub fn to_edited_message(&self, message: &Message, change_author: bool) -> NewMessage {
        let author = if change_author {
            normalize_name(&self.author)
        } else {
            message.author.clone()
        };

        NewMessage {
            subject: self.subject.clone(),
            author,
            email: self.email.clone(),
            homepage: self.homepage.clone(),
            problematic_site: self.problematic_site.clone(),
            content: normalize_content(&self.content),
            tags: normalize_tags(&self.tags),
            user_id: message.user_id,
            uuid: message.uuid.clone(),
        }
    }

    pub fn to_new_message(&self, ctx: &Ctx, uuid: Option<String>) -> NewMessage {
        let author = match ctx.current_user.as_deref() {
            Some(user) => user.username.clone(),
            None => normalize_name(&self.author),
        };

        NewMessage {
            subject: self.subject.clone(),
            author,
            email: self.email.clone(),
            homepage: self.homepage.clone(),
            problematic_site: self.problematic_site.clone(),
            content: normalize_content(&self.content),
            tags: normalize_tags(&self.tags),
            user_id: ctx.user_id(),
            uuid,
        }
    }
}

fn markdown_content(ctx: &Ctx, message: &Message) -> String {
    match message.format {
        MessageFormat::Cforum => cf_markdown::legacy::to_markdown(&message.content, &markdown_config(ctx).base),
        _ => message.content.clone(),
    }
}

pub fn normalize_content(content: &str) -> String {
    let content = content.replace("\r\n", "\n").replace('\r', "\n");
    let content = content.trim_end();

    let start = match content.find(|c: char| !c.is_whitespace()) {
        Some(first) => content[..first].rfind('\n').map_or(0, |newline| newline + 1),
        None => content.len(),
    };

    content[start..].to_owned()
}

pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::with_capacity(tags.len());

    for tag in tags {
        let tag = tag.trim().to_lowercase();

        if !tag.is_empty() && !normalized.contains(&tag) {
            normalized.push(tag);
        }
    }

    normalized
}

fn author(ctx: &Ctx, cookies: &Cookies) -> String {
    match ctx.current_user.as_deref() {
        Some(user) => user.username.clone(),
        None => cookie_value(cookies, AUTHOR_COOKIE).unwrap_or_default(),
    }
}

fn cookie_value(cookies: &Cookies, name: &str) -> Option<String> {
    let cookie = cookies.get(name)?;
    let value = cookie.value().trim();

    if value.is_empty() { None } else { Some(value.to_owned()) }
}
