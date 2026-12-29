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

use std::borrow::Cow;

use askama::Template;
use askama_web::WebTemplate;
use cf_core::config::Config;
use cf_domains::forums::Forum;
use cf_domains::messages::Message;
use cf_domains::paths as domain_paths;
use cf_domains::settings::{SortOrder, SortThreads, StandardView};
use cf_domains::tags::Tag;
use cf_domains::threads::Thread;
use cf_domains::threads::tree::{self, Node};
use serde::Deserialize;

use crate::middlewares::context::Ctx;
use crate::url_flags::UrlFlags;
use crate::view_options::{order_str, readmode_str};
use crate::views::subnav;
use crate::{helpers, paths};

#[cfg(test)]
mod tests;

#[derive(Debug, Deserialize)]
pub struct Params {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub unread: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleState {
    Pressed(bool),
    Expanded(bool),
}

impl ToggleState {
    pub fn is_on(self) -> bool {
        match self {
            Self::Pressed(on) | Self::Expanded(on) => on,
        }
    }

    pub fn aria_attr(self) -> &'static str {
        match self {
            Self::Pressed(_) => "aria-pressed",
            Self::Expanded(_) => "aria-expanded",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub url: String,
    pub label: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub preview_icon: Option<&'static str>,
    pub state: Option<ToggleState>,
    pub get: bool,
    pub active: bool,
}

struct Side {
    icon: &'static str,
    title: &'static str,
}

impl Action {
    fn post(url: String, label: &'static str, icon: &'static str) -> Self {
        Self {
            url,
            label,
            title: label,
            icon,
            preview_icon: None,
            state: None,
            get: false,
            active: false,
        }
    }

    fn get(url: String, label: &'static str, icon: &'static str) -> Self {
        Self {
            get: true,
            ..Self::post(url, label, icon)
        }
    }

    fn toggle(url: String, label: &'static str, state: ToggleState, on: Side, off: Side) -> Self {
        let (current, other) = if state.is_on() { (on, off) } else { (off, on) };

        Self {
            url,
            label,
            title: current.title,
            icon: current.icon,
            preview_icon: Some(other.icon),
            state: Some(state),
            get: false,
            active: state.is_on() && matches!(state, ToggleState::Pressed(_)),
        }
    }

    fn with_get(mut self) -> Self {
        self.get = true;
        self
    }
}

#[derive(Template, WebTemplate)]
#[template(path = "threads/_thread.html.j2")]
pub struct ThreadView<'a> {
    ctx: &'a Ctx,
    thread: &'a Thread,
    classes: String,
    id_prefix: &'static str,
    no_archive: bool,
    interesting: bool,
    root: Header<'a>,
    children: Option<MessageTree<'a>>,
}

#[derive(Template)]
#[template(path = "threads/_tree.html.j2")]
pub struct MessageTree<'a> {
    nodes: Vec<Header<'a>>,
}

#[derive(Template)]
#[template(path = "threads/_header.html.j2")]
pub struct Header<'a> {
    ctx: &'a Ctx,
    message: &'a Message,
    first: bool,
    id_prefix: Cow<'static, str>,
    heading_level: u8,
    current: Option<&'static str>,
    url: String,
    classes: String,
    status: String,
    show_subject: bool,
    original_poster: bool,
    tags: &'a [Tag],
    score: i32,
    score_title: String,
    score_details: String,
    count: Option<usize>,
    unread: Option<usize>,
    forum_plate: Option<&'a Forum>,
    no_answer: bool,
    message_actions: Vec<Action>,
    thread_actions: Vec<Action>,
    return_to: &'a str,
    children: Option<MessageTree<'a>>,
}

impl Header<'_> {
    pub fn with_id_prefix(mut self, id_prefix: impl Into<Cow<'static, str>>) -> Self {
        self.id_prefix = id_prefix.into();
        self
    }

    pub fn with_heading_level(mut self, heading_level: u8) -> Self {
        self.heading_level = heading_level;
        self
    }
}

struct HeaderContext<'a> {
    thread: &'a Thread,
    forum: Option<&'a Forum>,
    root: &'a Message,
    has_accepted: bool,
    id_prefix: &'static str,
    heading_level: u8,
    active: Option<i64>,
    current: Option<&'static str>,
    link_rm: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct TreeOptions {
    pub active: i64,
    pub mode: StandardView,
    pub rm: Option<StandardView>,
}

pub struct ThreadListBuilder<'a> {
    ctx: &'a Ctx,
    return_to: &'a str,
}

impl<'a> ThreadListBuilder<'a> {
    pub fn new(ctx: &'a Ctx, return_to: &'a str) -> Self {
        Self { ctx, return_to }
    }

    pub fn thread(&self, thread: &'a Thread) -> Option<ThreadView<'a>> {
        self.build(thread, None)
    }

    pub fn message_tree(&self, thread: &'a Thread, opts: TreeOptions) -> Option<ThreadView<'a>> {
        self.build(thread, Some(opts))
    }

    pub fn message_header(&self, thread: &'a Thread, message: &'a Message, with_actions: bool) -> Header<'a> {
        let hctx = HeaderContext {
            thread,
            forum: helpers::thread_forum(self.ctx, thread),
            root: message,
            has_accepted: message.flags.accepted,
            id_prefix: "",
            heading_level: 3,
            active: None,
            current: None,
            link_rm: None,
        };

        let node = Node {
            message,
            children: vec![],
        };

        let mut header = self.header(&hctx, &node, None, false, false);
        header.forum_plate = hctx.forum;

        if !with_actions {
            header.message_actions = vec![];
        }

        header
    }

    fn build(&self, thread: &'a Thread, opts: Option<TreeOptions>) -> Option<ThreadView<'a>> {
        let settings = &self.ctx.settings;
        let tree = thread.tree(settings.sort_messages.unwrap_or(SortOrder::Ascending))?;

        let open = thread.archived
            || self.ctx.current_user.is_none()
            || self.ctx.view_all_active()
            || tree::is_open(
                thread.open_state,
                settings.open_close_default,
                settings.open_close_close_when_read == Some(true),
                tree.all_read(),
            );
        let show_children = open || opts.is_some();

        let hctx = HeaderContext {
            thread,
            forum: helpers::thread_forum(self.ctx, thread),
            root: tree.message,
            has_accepted: thread.messages.iter().any(|m| m.flags.accepted),
            id_prefix: if opts.is_some() { "tree-" } else { "" },
            heading_level: if opts.is_some() { 3 } else { 2 },
            active: opts.map(|o| o.active),
            current: opts.map(|o| match o.mode {
                StandardView::ThreadView => "page",
                StandardView::NestedView => "true",
            }),
            link_rm: opts.and_then(|o| o.rm).map(readmode_str),
        };

        let mut root = self.header(&hctx, &tree, None, false, show_children);
        root.count = Some(tree.count());

        if self.ctx.current_user.is_some() {
            let unread = tree.unread_count();

            if unread > 0 {
                root.unread = Some(unread);
            }
        }

        if self.ctx.current_forum.is_none() {
            root.forum_plate = hctx.forum;
        }

        if self.ctx.view_all_in(thread.forum_id) {
            root.thread_actions = admin_thread_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, thread);
        } else if self.ctx.current_user.is_some() && !thread.archived {
            let toggle = if opts.is_some_and(|o| o.mode == StandardView::ThreadView) {
                None
            } else {
                Some(open)
            };

            root.thread_actions = thread_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, thread, toggle);
        }

        let mut classes = Vec::new();
        if thread.sticky {
            classes.push("sticky");
        }
        if thread.flags.no_archive {
            classes.push("no-archive");
        }
        if !show_children {
            classes.push("closed");
        }

        if !show_children && !tree.children.is_empty() {
            if !root.status.is_empty() {
                root.status.push_str(", ");
            }

            root.status.push_str("Thread zugeklappt, Antworten ausgeblendet");
        }

        Some(ThreadView {
            ctx: self.ctx,
            thread,
            classes: classes.join(" "),
            id_prefix: hctx.id_prefix,
            no_archive: thread.flags.no_archive,
            interesting: thread.messages.iter().any(|m| m.is_interesting),
            children: root.children.take(),
            root,
        })
    }

    fn header(
        &self,
        hctx: &HeaderContext<'a>,
        node: &Node<'a>,
        parent: Option<&'a Message>,
        parent_subscribed: bool,
        with_children: bool,
    ) -> Header<'a> {
        let settings = &self.ctx.settings;
        let message = node.message;
        let first = parent.is_none();

        let show_subject =
            !(settings.hide_subjects_unchanged == Some(true) && parent.is_some_and(|p| p.subject == message.subject));

        let tags = if settings.hide_repeating_tags == Some(true) && parent.is_some_and(|p| p.tags == message.tags) {
            &[]
        } else {
            message.tags.as_slice()
        };

        let children = if with_children && !node.children.is_empty() {
            Some(MessageTree {
                nodes: node
                    .children
                    .iter()
                    .map(|child| {
                        self.header(hctx, child, Some(message), parent_subscribed || message.is_subscribed, true)
                    })
                    .collect(),
            })
        } else {
            None
        };

        let message_actions = if self.ctx.view_all_in(hctx.thread.forum_id) {
            admin_message_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, hctx.thread, message)
        } else if self.ctx.current_user.is_some() {
            message_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, hctx.thread, message, parent_subscribed)
        } else {
            vec![]
        };

        let original_poster = !first && is_original_poster(hctx.root, message);
        let active = hctx.active == Some(message.message_id);
        let (mut classes, status) =
            message_classes(self.ctx, message, first, original_poster, first && hctx.has_accepted);

        if active {
            classes.push("active");
        }

        let url = paths::with_params(
            &domain_paths::message_url(&self.ctx.config, hctx.forum, hctx.thread, message.message_id),
            &self.ctx.url_flags,
            &[("rm", hctx.link_rm)],
        );

        Header {
            ctx: self.ctx,
            message,
            first,
            id_prefix: Cow::Borrowed(hctx.id_prefix),
            heading_level: hctx.heading_level,
            current: if active { hctx.current } else { None },
            url,
            classes: classes.join(" "),
            status: status.join(", "),
            show_subject,
            original_poster,
            tags,
            score: message.upvotes - message.downvotes,
            score_title: score_title(message),
            score_details: score_details(message),
            count: None,
            unread: None,
            forum_plate: None,
            no_answer: !self.ctx.view_all_in(hctx.thread.forum_id) && message.flags.no_answer(),
            message_actions,
            thread_actions: vec![],
            return_to: self.return_to,
            children,
        }
    }
}

pub fn message_classes(
    ctx: &Ctx,
    message: &Message,
    first: bool,
    original_poster: bool,
    has_accepted: bool,
) -> (Vec<&'static str>, Vec<&'static str>) {
    let highlights = author_highlights(ctx, message.user_id, &message.author);
    let mut classes = Vec::new();
    let mut status = Vec::new();

    if first {
        classes.push("first");
    }

    if message.deleted {
        classes.push("deleted");
        status.push("gelöscht");
    }

    if message.is_read {
        classes.push("visited");
        status.push("gelesen");
    }

    if message.is_subscribed {
        classes.push("subscribed");
        status.push("abonniert");
    }

    if message.is_interesting {
        classes.push("interesting");
        status.push("als interessant markiert");
    }

    if highlights.suspicious {
        classes.push("suspicious");
        status.push("Name enthält ungewöhnliche Zeichen");
    }

    if highlights.own {
        classes.push("highlighted-self");
        status.push("eigener Beitrag");
    }

    if highlights.highlighted {
        classes.push("highlighted-user");
        status.push("hervorgehobener Autor");
    }

    if original_poster {
        status.push("vom Thread-Ersteller");
    }

    if message.flags.no_answer() {
        status.push("geschlossen");
    }

    if has_accepted {
        classes.push("has-accepted-answer");
    }

    if message.flags.accepted {
        classes.push("accepted-answer");
        status.push("akzeptierte Antwort");
    }

    (classes, status)
}

pub fn thread_actions(
    config: &Config,
    flags: &UrlFlags,
    forum: Option<&Forum>,
    thread: &Thread,
    toggle: Option<bool>,
) -> Vec<Action> {
    let mut actions = Vec::with_capacity(3);

    if let Some(open) = toggle {
        actions.push(Action::toggle(
            paths::thread_action_url(config, flags, forum, thread, if open { "close" } else { "open" }),
            "Antworten anzeigen",
            ToggleState::Expanded(open),
            Side {
                icon: "svg-folder-open",
                title: "Thread schließen",
            },
            Side {
                icon: "svg-folder-closed",
                title: "Thread öffnen",
            },
        ));
    }

    actions.push(if thread.is_invisible {
        Action::post(
            paths::thread_action_url(config, flags, forum, thread, "unhide"),
            "Thread wieder einblenden",
            "svg-recycle",
        )
    } else {
        Action::post(paths::thread_action_url(config, flags, forum, thread, "hide"), "Thread ausblenden", "svg-remove")
    });
    actions.push(Action::post(
        paths::thread_action_url(config, flags, forum, thread, "mark-read"),
        "Thread gelesen markieren",
        "svg-check-mark",
    ));

    actions
}

pub fn admin_thread_actions(config: &Config, flags: &UrlFlags, forum: Option<&Forum>, thread: &Thread) -> Vec<Action> {
    let move_action = Action::get(
        paths::thread_action_url(config, flags, forum, thread, "move"),
        "Bewege diesen Thread in ein anderes Forum.",
        "svg-move-thread",
    );

    if thread.archived {
        return vec![move_action];
    }

    vec![
        Action::toggle(
            paths::thread_action_url(config, flags, forum, thread, if thread.sticky { "unsticky" } else { "sticky" }),
            "Thread angepinnt",
            ToggleState::Pressed(thread.sticky),
            Side {
                icon: "svg-sticky",
                title: "Thread lösen",
            },
            Side {
                icon: "svg-unsticky",
                title: "Thread anpinnen",
            },
        ),
        move_action,
        Action::toggle(
            paths::thread_action_url(
                config,
                flags,
                forum,
                thread,
                if thread.flags.no_archive {
                    "do-archive"
                } else {
                    "no-archive"
                },
            ),
            "Thread nicht archivieren",
            ToggleState::Pressed(thread.flags.no_archive),
            Side {
                icon: "svg-no-archive",
                title: "Archivierung wieder einschalten",
            },
            Side {
                icon: "svg-do-archive",
                title: "Archivierung ausschalten",
            },
        ),
    ]
}

pub fn message_actions(
    config: &Config,
    flags: &UrlFlags,
    forum: Option<&Forum>,
    thread: &Thread,
    message: &Message,
    parent_subscribed: bool,
) -> Vec<Action> {
    let markable = !message.deleted && !thread.root().is_some_and(|root| root.deleted);
    let mut actions = Vec::new();

    if markable || message.is_interesting {
        actions.push(Action::toggle(
            paths::message_action_url(
                config,
                flags,
                forum,
                thread,
                message.message_id,
                if message.is_interesting {
                    "boring"
                } else {
                    "interesting"
                },
            ),
            "Interessant",
            ToggleState::Pressed(message.is_interesting),
            Side {
                icon: "svg-mark-interesting",
                title: "Nicht mehr interessant",
            },
            Side {
                icon: "svg-mark-boring",
                title: "Interessant markieren",
            },
        ));
    }

    if !thread.archived && !parent_subscribed && (markable || message.is_subscribed) {
        actions.push(Action::toggle(
            paths::message_action_url(
                config,
                flags,
                forum,
                thread,
                message.message_id,
                if message.is_subscribed {
                    "unsubscribe"
                } else {
                    "subscribe"
                },
            ),
            "Abonniert",
            ToggleState::Pressed(message.is_subscribed),
            Side {
                icon: "svg-subscribe",
                title: "Abonnement beenden",
            },
            Side {
                icon: "svg-unsubscribe",
                title: "Abonnieren",
            },
        ));
    }

    actions
}

pub fn admin_message_actions(
    config: &Config,
    flags: &UrlFlags,
    forum: Option<&Forum>,
    thread: &Thread,
    message: &Message,
) -> Vec<Action> {
    let mut actions = Vec::new();

    if message.deleted {
        actions.push(Action::post(
            paths::message_action_url(config, flags, forum, thread, message.message_id, "restore"),
            "diesen Beitrag wiederherstellen",
            "svg-restore",
        ));
    }

    actions.push(Action::get(
        paths::message_action_url(config, flags, forum, thread, message.message_id, "delete"),
        "diesen Beitrag löschen",
        "svg-delete",
    ));

    if thread.archived {
        return actions;
    }

    let no_answer = message.flags.no_answer();
    let answer_toggle = Action::toggle(
        paths::message_action_url(
            config,
            flags,
            forum,
            thread,
            message.message_id,
            if no_answer { "answer" } else { "no-answer" },
        ),
        "Antworten gesperrt",
        ToggleState::Pressed(no_answer),
        Side {
            icon: "no-answer",
            title: "Antworten auf diesen Beitrag erlauben",
        },
        Side {
            icon: "do-answer",
            title: "Antworten auf diesen Beitrag verbieten",
        },
    );
    actions.push(if no_answer {
        answer_toggle
    } else {
        answer_toggle.with_get()
    });

    if message.parent_id.is_some() {
        actions.push(Action::get(
            paths::message_action_url(config, flags, forum, thread, message.message_id, "split"),
            "Teile Thread mit diesem Beitrag als neuen Ursprungsbeitrag",
            "svg-split-thread",
        ));
    }

    actions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthorHighlights {
    pub own: bool,
    pub highlighted: bool,
    pub suspicious: bool,
}

pub fn author_highlights(ctx: &Ctx, user_id: Option<i64>, name: &str) -> AuthorHighlights {
    let settings = &ctx.settings;
    let normalized = name.trim().to_lowercase();

    AuthorHighlights {
        own: settings.highlight_self == Some(true)
            && ctx
                .current_user
                .as_ref()
                .is_some_and(|user| user_id == Some(user.user_id)),
        highlighted: settings
            .highlighted_users
            .iter()
            .any(|u| u.trim().to_lowercase() == normalized),
        suspicious: settings.mark_suspicious == Some(true) && is_suspicious(name),
    }
}

fn is_suspicious(author: &str) -> bool {
    author.chars().any(|c| !('\u{20}'..='\u{ff}').contains(&c))
}

pub fn is_original_poster(root: &Message, message: &Message) -> bool {
    match (root.user_id, message.user_id) {
        (Some(root_id), Some(id)) => root_id == id,
        (None, None) => root
            .uuid
            .as_deref()
            .is_some_and(|uuid| !uuid.is_empty() && message.uuid.as_deref() == Some(uuid)),
        _ => false,
    }
}

pub fn score_title(message: &Message) -> String {
    format_score_title(message.upvotes.into(), message.downvotes.into())
}

pub fn format_score_title(upvotes: i64, downvotes: i64) -> String {
    if upvotes + downvotes == 0 {
        "Bewertung: noch keine Stimmen".to_owned()
    } else {
        format!("Bewertung: {} ({})", format_score(upvotes, downvotes), format_score_details(upvotes, downvotes))
    }
}

pub fn score_details(message: &Message) -> String {
    format_score_details(message.upvotes.into(), message.downvotes.into())
}

pub fn format_score_details(upvotes: i64, downvotes: i64) -> String {
    if upvotes + downvotes == 0 {
        "noch keine Stimmen".to_owned()
    } else {
        format!("{upvotes} positiv, {downvotes} negativ")
    }
}

pub fn score_str(message: &Message) -> String {
    format_score(message.upvotes.into(), message.downvotes.into())
}

pub fn format_score(upvotes: i64, downvotes: i64) -> String {
    let score = upvotes - downvotes;

    if upvotes + downvotes == 0 {
        "–".to_owned()
    } else if score == 0 {
        "±0".to_owned()
    } else if score > 0 {
        format!("+{score}")
    } else {
        format!("−{}", score.unsigned_abs())
    }
}

pub fn list_title(ctx: &Ctx, params: &Params, unanswered: bool) -> String {
    match (unanswered, params.unread, ctx.current_forum.as_deref().map(|f| f.name.as_str())) {
        (true, _, Some(name)) => format!("unbeantwortete Threads – {name}"),
        (true, _, None) => "unbeantwortete Threads".to_owned(),
        (false, true, Some(name)) => format!("ungelesene Threads – {name}"),
        (false, true, None) => "ungelesene Threads".to_owned(),
        (false, false, Some(name)) => name.to_owned(),
        (false, false, None) => "Alle Foren".to_owned(),
    }
}

pub fn read_toggle(
    user_id: Option<i64>,
    hide_read_setting: bool,
    base_url: &str,
    flags: &UrlFlags,
    ctx: &Ctx,
    params: &Params,
) -> Option<subnav::NavLink> {
    if user_id.is_some() && hide_read_setting && !params.unread && !ctx.view_all_active() {
        if flags.show_read {
            Some(subnav::NavLink::nofollow(
                "gelesene Threads ausblenden",
                paths::with_params(base_url, flags, &[("srt", None)]),
            ))
        } else {
            Some(subnav::NavLink::nofollow(
                "gelesene Threads anzeigen",
                paths::with_params(base_url, flags, &[("srt", Some("yes"))]),
            ))
        }
    } else {
        None
    }
}

pub fn order_links(
    order: Option<SortThreads>,
    user_id: Option<i64>,
    page: i64,
    base_url: &str,
    flags: &UrlFlags,
) -> Vec<subnav::NavLink> {
    if user_id.is_none() {
        let current = order.unwrap_or(SortThreads::NewestFirst);

        [
            (SortThreads::Ascending, "aufsteigend sortieren"),
            (SortThreads::Descending, "absteigend sortieren"),
            (SortThreads::NewestFirst, "neueste zuerst"),
        ]
        .into_iter()
        .filter(|(order, _)| *order != current)
        .map(|(order, label)| {
            subnav::NavLink::nofollow(
                label,
                helpers::page_url(base_url, flags, &[("order", Some(order_str(order)))], page),
            )
        })
        .collect()
    } else {
        vec![]
    }
}
