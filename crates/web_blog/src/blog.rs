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

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use axum::response::Response;
use cf_domains::forums::Forum;
use cf_domains::page_cache::CachePolicy;
use cf_domains::paths as domain_paths;
use cf_domains::policies::{CreateArticle, Policy};
use cf_domains::threads::Thread;
use jiff_sqlx::DateTime;
use regex::Regex;

use crate::error::WebError;
use crate::helpers::{self, MONTH_NAMES};
use crate::middlewares::context::Ctx;
use crate::views::message::{markdown_config, render_body};
use crate::views::subnav::{NavLink, view_all_link};
use crate::{page_cache, paths};

#[cfg(test)]
mod tests;

const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const ARCHIVED_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const DEFAULT_DATE_FORMAT: &str = "%d. %B %Y";
const MORE_MARKERS: [&str; 2] = ["<!--more-->", "</p>"];

static EMPTY_PARAGRAPH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<p>\s*</p>").unwrap());

pub fn cacheable(ctx: &Ctx, response: Response, archived: bool) -> Response {
    let max_age = if archived { Some(ARCHIVED_MAX_AGE) } else { None };

    let policy = CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age,
    };

    page_cache::cacheable(ctx, response, policy)
}

pub fn blog_forum(ctx: &Ctx) -> Result<Arc<Forum>, WebError> {
    if !ctx.is_blog {
        return Err(WebError::NotFound);
    }

    match &ctx.current_forum {
        Some(forum) if forum.host.is_some() => Ok(forum.clone()),
        _ => Err(WebError::NotFound),
    }
}

pub fn blog_path_url(ctx: &Ctx, forum: &Forum, path: &str) -> String {
    let base = domain_paths::blog_url(&ctx.config, forum).unwrap_or_else(|| domain_paths::root_url(&ctx.config));
    paths::with_params(&format!("{base}{path}"), &ctx.url_flags, &[])
}

pub fn view_all(ctx: &Ctx, base: Option<String>) -> Option<NavLink> {
    view_all_link(ctx, &base?)
}

pub fn new_article_url(ctx: &Ctx, forum: &Forum) -> Option<String> {
    if CreateArticle::new(ctx.actor(), forum).allowed() {
        Some(paths::blog_new_article_url(ctx, forum))
    } else {
        None
    }
}

pub struct TagLink {
    pub name: String,
    pub url: String,
}

pub struct Article {
    pub url: String,
    pub subject: String,
    pub author: String,
    pub author_url: Option<String>,
    pub draft: bool,
    pub deleted: bool,
    pub date: String,
    pub datetime: String,
    pub comments: usize,
    pub thumbnail: Option<String>,
    pub thumbnail_alt: String,
    pub excerpt: Option<String>,
    pub content: Option<String>,
    pub tags: Vec<TagLink>,
}

impl Article {
    pub fn comments_label(&self) -> String {
        match self.comments {
            0 => "keine Kommentare".to_owned(),
            1 => "1 Kommentar".to_owned(),
            count => format!("{count} Kommentare"),
        }
    }
}

pub fn preview(ctx: &Ctx, forum: &Forum, thread: &Thread) -> Option<Article> {
    build(ctx, forum, thread, false)
}

pub fn full(ctx: &Ctx, forum: &Forum, thread: &Thread) -> Option<Article> {
    build(ctx, forum, thread, true)
}

fn build(ctx: &Ctx, forum: &Forum, thread: &Thread, full: bool) -> Option<Article> {
    let message = thread.root()?;
    let markdown = markdown_config(ctx);
    let excerpt = message.excerpt.as_deref().filter(|excerpt| !excerpt.is_empty());
    let id = format!("m{}", message.message_id);
    let excerpt_id = format!("{id}-e");

    let (excerpt, content) = if full {
        (
            excerpt.map(|excerpt| render_body(ctx, &markdown, message, excerpt, 2, &excerpt_id)),
            Some(render_body(ctx, &markdown, message, &message.content, 2, &id)),
        )
    } else {
        let teaser = match excerpt {
            Some(excerpt) => render_body(ctx, &markdown, message, excerpt, 2, &excerpt_id),
            None => cut_teaser(&render_body(ctx, &markdown, message, &message.content, 2, &id)),
        };

        (Some(teaser), None)
    };

    Some(Article {
        url: paths::blog_article_url(ctx, forum, thread),
        subject: message.subject.clone(),
        author: message.author.clone(),
        author_url: message.user_id.map(|user_id| paths::user_url(ctx, user_id)),
        draft: message.draft,
        deleted: message.deleted,
        date: blog_date(ctx, &thread.created_at),
        datetime: helpers::iso_datetime(&thread.created_at),
        comments: thread.messages.len().saturating_sub(1),
        thumbnail: domain_paths::thumbnail_url(&ctx.config, message),
        thumbnail_alt: message.thumbnail_alt.clone().unwrap_or_default(),
        excerpt,
        content,
        tags: message
            .tags
            .iter()
            .map(|tag| TagLink {
                name: tag.tag_name.clone(),
                url: paths::blog_tag_url(ctx, forum, &tag.slug),
            })
            .collect(),
    })
}

fn cut_teaser(html: &str) -> String {
    let html = EMPTY_PARAGRAPH.replace_all(html, "");
    let cut = MORE_MARKERS
        .iter()
        .filter_map(|marker| html.find(marker).map(|pos| (pos, marker.len())))
        .min_by_key(|(pos, _)| *pos);

    match cut {
        Some((pos, len)) if html[pos..].starts_with("</p>") => html[..pos + len].to_owned(),
        Some((pos, _)) => html[..pos].to_owned(),
        None => html.into_owned(),
    }
}

pub fn blog_date(ctx: &Ctx, value: &DateTime) -> String {
    let format = match ctx.settings.date_format_blog_index.as_deref() {
        Some(format) if !format.is_empty() => format,
        _ => DEFAULT_DATE_FORMAT,
    };

    let month = usize::from(cf_core::time::local(value).month().unsigned_abs());
    let format = match MONTH_NAMES.get(month.wrapping_sub(1)) {
        Some(name) => format.replace("%B", name),
        None => format.to_owned(),
    };

    helpers::format_date(value, Some(&format))
}

pub fn month_name(month: u8) -> &'static str {
    MONTH_NAMES
        .get(usize::from(month).wrapping_sub(1))
        .copied()
        .unwrap_or_default()
}

pub fn parse_month(value: &str) -> Option<u8> {
    let index = domain_paths::MONTHS.iter().position(|m| *m == value)?;
    u8::try_from(index + 1).ok()
}

pub fn numeric_month(value: &str) -> Option<&'static str> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let month = value.parse::<usize>().ok()?;
    domain_paths::MONTHS.get(month.checked_sub(1)?).copied()
}

pub fn parse_year(value: &str) -> Option<i16> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    value.parse().ok()
}
