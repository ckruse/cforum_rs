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

use askama::Template;
use cf_domains::paths as domain_paths;
use cf_domains::threads::Thread;

use crate::middlewares::context::Ctx;
use crate::paths;
use crate::url_flags::UrlFlags;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavLink {
    pub label: String,
    pub url: String,
}

impl NavLink {
    pub fn new(label: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            url: url.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubnavItem {
    Link {
        label: String,
        url: String,
        current: bool,
        nofollow: bool,
    },
    Button {
        label: String,
        url: String,
        page: i64,
    },
}

impl SubnavItem {
    fn link(label: impl Into<String>, url: impl Into<String>) -> Self {
        Self::Link {
            label: label.into(),
            url: url.into(),
            current: false,
            nofollow: false,
        }
    }

    fn from_nav_link(link: NavLink) -> Self {
        Self::link(link.label, link.url)
    }
}

#[derive(Debug, Default)]
pub struct PageNav<'a> {
    pub forum_current: bool,
    pub readmode_toggle: Option<NavLink>,
    pub actions: Vec<NavLink>,
    pub sort_links: Vec<NavLink>,
    pub thread: Option<&'a Thread>,
    pub view_all_base: Option<String>,
    pub archive: bool,
    pub mark_all_read: Option<i64>,
    pub read_toggle: Option<NavLink>,
}

#[derive(Template, Debug)]
#[template(path = "layout/_subnav.html.j2")]
pub struct Subnav {
    items: Vec<SubnavItem>,
}

impl Subnav {
    pub fn default_for(ctx: &Ctx) -> Self {
        Self::build(ctx, PageNav::default())
    }

    pub fn build(ctx: &Ctx, page: PageNav<'_>) -> Self {
        let config = &ctx.config;
        let forum = ctx.current_forum.as_deref();
        let mut items = Vec::new();

        if let Some(forum) = forum {
            items.push(SubnavItem::Link {
                label: forum.name.clone(),
                url: paths::forum_url(ctx, Some(forum)),
                current: page.forum_current,
                nofollow: false,
            });
        }

        if let Some(toggle) = page.readmode_toggle {
            items.push(SubnavItem::from_nav_link(toggle));
        }

        items.extend(page.actions.into_iter().map(SubnavItem::from_nav_link));
        items.extend(page.sort_links.into_iter().map(SubnavItem::from_nav_link));

        if let Some(thread) = page.thread {
            let thread_forum = ctx
                .visible_forums
                .iter()
                .map(Arc::as_ref)
                .find(|f| f.forum_id == thread.forum_id);
            items.push(SubnavItem::link("Atom-Feed", domain_paths::thread_atom_url(config, thread_forum, thread)));
            items.push(SubnavItem::link("RSS-Feed", domain_paths::thread_rss_url(config, thread_forum, thread)));
        }

        if ctx.can_moderate
            && let Some(base) = page.view_all_base.as_deref()
        {
            items.push(view_all_toggle(base, &ctx.url_flags));
        }

        if page.archive {
            items.push(SubnavItem::link("archivierte Beiträge", paths::archive_url(ctx, forum)));
        }

        if let Some(page_no) = page.mark_all_read {
            items.push(SubnavItem::Button {
                label: "markiere alle Beiträge als gelesen".to_owned(),
                url: paths::with_params(&domain_paths::mark_all_read_url(config, forum), &ctx.url_flags, &[]),
                page: page_no,
            });
        }

        if let Some(toggle) = page.read_toggle {
            items.push(SubnavItem::from_nav_link(toggle));
        }

        if ctx.current_user.is_some() {
            items.push(SubnavItem::link(
                "als interessant markierte Beiträge",
                paths::with_params(&domain_paths::interesting_url(config), &ctx.url_flags, &[]),
            ));
            items.push(SubnavItem::link(
                "abonnierte Beiträge",
                paths::with_params(&domain_paths::subscriptions_url(config), &ctx.url_flags, &[]),
            ));
            items.push(SubnavItem::link(
                "ausgeblendete Threads",
                paths::with_params(&domain_paths::invisible_url(config), &ctx.url_flags, &[]),
            ));
        }

        if ctx.original_path == "/" {
            items.push(SubnavItem::link("Medaillen", domain_paths::badges_url(config)));
            items.push(SubnavItem::link("Termine", domain_paths::events_url(config)));
            items.push(SubnavItem::link("Tags", domain_paths::tags_path(config)));
        }

        Self { items }
    }
}

pub fn view_all_link(ctx: &Ctx, base: &str) -> Option<NavLink> {
    if ctx.can_moderate {
        Some(toggle_link(base, &ctx.url_flags))
    } else {
        None
    }
}

fn toggle_link(base: &str, flags: &UrlFlags) -> NavLink {
    if flags.view_all {
        NavLink::new("Administrator-Ansicht deaktivieren", paths::with_params(base, flags, &[("view_all", None)]))
    } else {
        NavLink::new("Administrator-Ansicht", paths::with_params(base, flags, &[("view_all", Some("yes"))]))
    }
}

fn view_all_toggle(base: &str, flags: &UrlFlags) -> SubnavItem {
    let NavLink { label, url } = toggle_link(base, flags);

    SubnavItem::Link {
        label,
        url,
        current: false,
        nofollow: true,
    }
}
