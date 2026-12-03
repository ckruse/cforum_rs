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

use std::sync::Arc;

use atom_syndication::{
    ContentBuilder, Entry, EntryBuilder, FeedBuilder, FixedDateTime, LinkBuilder, Person, PersonBuilder,
};
use cf_core::time;
use cf_domains::forums::Forum;
use cf_domains::messages::{Message, MessageWithThread};
use cf_domains::paths;
use cf_domains::tags::Tag;
use cf_domains::threads::Thread;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use rss::extension::atom::AtomExtension;
use rss::{ChannelBuilder, GuidBuilder, Item, ItemBuilder};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::views::message::{markdown_config, render_body};

#[cfg(test)]
mod tests;

pub const ATOM_CONTENT_TYPE: &str = "application/atom+xml; charset=utf-8";
pub const RSS_CONTENT_TYPE: &str = "application/rss+xml; charset=utf-8";

const FEED_ID: &str = "tag:forum.selfhtml.org,2005:/self";
const DEFAULT_DESCRIPTION: &str = "Forum als Ergänzung zum SELFHTML-Wiki und zur Dokumentation SELFHTML";

pub fn atom_index_feed(ctx: &Ctx, threads: &[Thread]) -> Result<String, WebError> {
    let newest = threads
        .iter()
        .max_by_key(|t| t.latest_message)
        .map(|t| t.latest_message.to_jiff())
        .unwrap_or_else(time::now_utc);

    let markdown = markdown_config(ctx);
    let mut entries = Vec::with_capacity(threads.len());

    for thread in threads {
        if let Some(entry) = atom_entry(ctx, &markdown, thread)? {
            entries.push(entry);
        }
    }

    let feed = FeedBuilder::default()
        .id(index_feed_id(ctx))
        .lang("de".to_owned())
        .title(ctx.forum_name())
        .link(
            LinkBuilder::default()
                .rel("alternate")
                .mime_type("text/html".to_owned())
                .href(index_url(ctx))
                .build(),
        )
        .link(
            LinkBuilder::default()
                .rel("self")
                .mime_type("application/atom+xml".to_owned())
                .href(index_atom_url(ctx))
                .build(),
        )
        .updated(to_chrono(newest)?)
        .entries(entries)
        .build();

    Ok(feed.to_string())
}

pub fn rss_index_feed(ctx: &Ctx, threads: &[Thread]) -> Result<String, WebError> {
    let markdown = markdown_config(ctx);
    let mut items = Vec::with_capacity(threads.len());

    for thread in threads {
        if let Some(item) = rss_item(ctx, &markdown, thread)? {
            items.push(item);
        }
    }

    let self_link = LinkBuilder::default()
        .rel("self")
        .mime_type("application/rss+xml".to_owned())
        .href(index_rss_url(ctx))
        .build();

    let channel = ChannelBuilder::default()
        .title(ctx.forum_name())
        .link(index_url(ctx))
        .description(feed_description(ctx))
        .atom_ext(AtomExtension { links: vec![self_link] })
        .items(items)
        .build();

    Ok(channel.to_string())
}

pub fn atom_thread_feed(ctx: &Ctx, thread: &Thread) -> Result<String, WebError> {
    let root = thread.root().ok_or(WebError::NotFound)?;
    let markdown = markdown_config(ctx);

    let entries = thread
        .messages
        .iter()
        .map(|message| atom_message_entry(ctx, &markdown, thread, message))
        .collect::<Result<Vec<_>, _>>()?;

    let feed = FeedBuilder::default()
        .id(FEED_ID)
        .lang("de".to_owned())
        .title(thread_feed_title(ctx, root))
        .link(
            LinkBuilder::default()
                .rel("alternate")
                .mime_type("text/html".to_owned())
                .href(paths::message_link(&ctx.config, thread_forum(ctx, thread), thread, root))
                .build(),
        )
        .link(
            LinkBuilder::default()
                .rel("self")
                .mime_type("application/atom+xml".to_owned())
                .href(paths::thread_atom_url(&ctx.config, ctx.current_forum.as_deref(), thread))
                .build(),
        )
        .updated(to_chrono(thread.latest_message.to_jiff())?)
        .entries(entries)
        .build();

    Ok(feed.to_string())
}

pub fn atom_tag_feed(ctx: &Ctx, tag: &Tag, messages: &[MessageWithThread]) -> Result<String, WebError> {
    let newest = messages
        .iter()
        .map(|tagged| tagged.message.created_at.to_jiff())
        .max()
        .unwrap_or_else(time::now_utc);

    let markdown = markdown_config(ctx);

    let entries = messages
        .iter()
        .map(|tagged| atom_message_entry(ctx, &markdown, &tagged.thread, &tagged.message))
        .collect::<Result<Vec<_>, _>>()?;

    let feed = FeedBuilder::default()
        .id(format!("{FEED_ID}/tags/{}", tag.slug))
        .lang("de".to_owned())
        .title(format!("Beiträge zum Tag „{}“ – {}", tag.tag_name, ctx.site_name()))
        .link(
            LinkBuilder::default()
                .rel("alternate")
                .mime_type("text/html".to_owned())
                .href(paths::show_tag_path(&ctx.config, tag))
                .build(),
        )
        .link(
            LinkBuilder::default()
                .rel("self")
                .mime_type("application/atom+xml".to_owned())
                .href(paths::tag_feed_path(&ctx.config, tag))
                .build(),
        )
        .updated(to_chrono(newest)?)
        .entries(entries)
        .build();

    Ok(feed.to_string())
}

pub fn rss_thread_feed(ctx: &Ctx, thread: &Thread) -> Result<String, WebError> {
    let root = thread.root().ok_or(WebError::NotFound)?;
    let markdown = markdown_config(ctx);

    let items = thread
        .messages
        .iter()
        .map(|message| rss_message_item(ctx, &markdown, thread, message))
        .collect::<Result<Vec<_>, _>>()?;

    let self_link = LinkBuilder::default()
        .rel("self")
        .mime_type("application/rss+xml".to_owned())
        .href(paths::thread_rss_url(&ctx.config, ctx.current_forum.as_deref(), thread))
        .build();

    let channel = ChannelBuilder::default()
        .title(thread_feed_title(ctx, root))
        .link(paths::forum_url(&ctx.config, ctx.current_forum.as_deref()))
        .description(feed_description(ctx))
        .atom_ext(AtomExtension { links: vec![self_link] })
        .items(items)
        .build();

    Ok(channel.to_string())
}

fn atom_entry(ctx: &Ctx, markdown: &cf_markdown::Config, thread: &Thread) -> Result<Option<Entry>, WebError> {
    let Some(message) = thread.root() else {
        return Ok(None);
    };

    let forum = thread_forum(ctx, thread);
    let message_url = paths::message_link(&ctx.config, forum, thread, message);
    let entry_id = forum
        .and_then(|forum| paths::blog_article_url(&ctx.config, forum, thread))
        .unwrap_or_else(|| paths::thread_url(&ctx.config, forum, thread));

    let entry = EntryBuilder::default()
        .id(entry_id)
        .author(atom_author(message))
        .published(to_chrono(thread.created_at.to_jiff())?)
        .updated(to_chrono(thread.updated_at.to_jiff())?)
        .link(
            LinkBuilder::default()
                .rel("alternate")
                .mime_type("text/html".to_owned())
                .href(message_url)
                .build(),
        )
        .title(xml_safe(&message.subject))
        .content(
            ContentBuilder::default()
                .content_type("html".to_owned())
                .value(xml_safe(&message_html(ctx, markdown, message)))
                .build(),
        )
        .build();

    Ok(Some(entry))
}

fn atom_message_entry(
    ctx: &Ctx,
    markdown: &cf_markdown::Config,
    thread: &Thread,
    message: &Message,
) -> Result<Entry, WebError> {
    let message_url = paths::message_link(&ctx.config, thread_forum(ctx, thread), thread, message);

    let entry = EntryBuilder::default()
        .id(message_url.clone())
        .author(atom_author(message))
        .published(to_chrono(message.created_at.to_jiff())?)
        .updated(to_chrono(message.updated_at.to_jiff())?)
        .link(
            LinkBuilder::default()
                .rel("alternate")
                .mime_type("text/html".to_owned())
                .href(message_url)
                .build(),
        )
        .title(xml_safe(&message.subject))
        .content(
            ContentBuilder::default()
                .content_type("html".to_owned())
                .value(xml_safe(&message_html(ctx, markdown, message)))
                .build(),
        )
        .build();

    Ok(entry)
}

fn rss_item(ctx: &Ctx, markdown: &cf_markdown::Config, thread: &Thread) -> Result<Option<Item>, WebError> {
    thread
        .root()
        .map(|message| rss_message_item(ctx, markdown, thread, message))
        .transpose()
}

fn rss_message_item(
    ctx: &Ctx,
    markdown: &cf_markdown::Config,
    thread: &Thread,
    message: &Message,
) -> Result<Item, WebError> {
    let message_url = paths::message_link(&ctx.config, thread_forum(ctx, thread), thread, message);

    let item = ItemBuilder::default()
        .title(xml_safe(&message.subject))
        .link(message_url.clone())
        .guid(GuidBuilder::default().value(message_url).permalink(true).build())
        .pub_date(to_rfc2822(message.created_at.to_jiff())?)
        .description(xml_safe(&message_html(ctx, markdown, message)))
        .build();

    Ok(item)
}

fn atom_author(message: &Message) -> Person {
    let mut author = PersonBuilder::default();
    author.name(message.author.as_str());

    if let Some(email) = message.email.as_deref().filter(|e| !e.is_empty()) {
        author.email(email.to_owned());
    }

    if let Some(homepage) = message.homepage.as_deref().filter(|h| !h.is_empty()) {
        author.uri(homepage.to_owned());
    }

    author.build()
}

fn feed_description(ctx: &Ctx) -> &str {
    ctx.current_forum
        .as_deref()
        .and_then(|f| f.description.as_deref())
        .filter(|d| !d.is_empty())
        .unwrap_or(DEFAULT_DESCRIPTION)
}

fn thread_feed_title(ctx: &Ctx, root: &Message) -> String {
    xml_safe(&format!("{} – {}", root.subject, ctx.forum_name()))
}

fn to_chrono(dt: DateTime) -> Result<FixedDateTime, WebError> {
    let ts = dt
        .to_zoned_datetime(TimeZone::UTC)
        .map_err(|e| WebError::Internal(e.to_string()))?
        .timestamp();

    Ok(chrono::DateTime::from_timestamp_nanos(ts.as_nanosecond() as i64).fixed_offset())
}

fn to_rfc2822(dt: DateTime) -> Result<String, WebError> {
    let zoned = dt
        .to_zoned_datetime(TimeZone::UTC)
        .map_err(|e| WebError::Internal(e.to_string()))?;
    jiff::fmt::rfc2822::to_string(&zoned).map_err(|e| WebError::Internal(e.to_string()))
}

fn blog_forum(ctx: &Ctx) -> Option<&Forum> {
    if ctx.is_blog {
        ctx.current_forum.as_deref()
    } else {
        None
    }
}

fn index_feed_id(ctx: &Ctx) -> String {
    blog_forum(ctx)
        .and_then(|forum| paths::blog_url(&ctx.config, forum))
        .unwrap_or_else(|| FEED_ID.to_owned())
}

fn index_url(ctx: &Ctx) -> String {
    blog_forum(ctx)
        .and_then(|forum| paths::blog_url(&ctx.config, forum))
        .unwrap_or_else(|| paths::forum_url(&ctx.config, ctx.current_forum.as_deref()))
}

fn index_atom_url(ctx: &Ctx) -> String {
    blog_forum(ctx)
        .and_then(|forum| paths::blog_atom_url(&ctx.config, forum))
        .unwrap_or_else(|| paths::atom_url(&ctx.config, ctx.current_forum.as_deref()))
}

fn index_rss_url(ctx: &Ctx) -> String {
    blog_forum(ctx)
        .and_then(|forum| paths::blog_rss_url(&ctx.config, forum))
        .unwrap_or_else(|| paths::rss_url(&ctx.config, ctx.current_forum.as_deref()))
}

fn thread_forum<'a>(ctx: &'a Ctx, thread: &Thread) -> Option<&'a Forum> {
    ctx.visible_forums
        .iter()
        .map(Arc::as_ref)
        .find(|f| f.forum_id == thread.forum_id)
}

fn message_html(ctx: &Ctx, markdown: &cf_markdown::Config, message: &Message) -> String {
    let mut html = String::new();

    if let Some(excerpt) = message.excerpt.as_deref().filter(|e| !e.is_empty()) {
        html.push_str(&render_body(ctx, markdown, message, excerpt, 2, &format!("m{}-e", message.message_id)));
    }

    html.push_str(&render_body(ctx, markdown, message, &message.content, 2, &format!("m{}", message.message_id)));

    html
}

fn xml_safe(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}' => c,
            _ => ' ',
        })
        .collect()
}
