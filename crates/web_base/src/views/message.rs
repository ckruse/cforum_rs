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

use std::collections::HashSet;
use std::sync::Arc;

use askama::Template;
use cf_domains::forums::{Forum, ForumType};
use cf_domains::messages::rendering::settings_markdown_config;
use cf_domains::messages::votes::VoteState;
use cf_domains::messages::{Message, MessageFormat};
use cf_domains::moderation_queue::Reason;
use cf_domains::paths as domain_paths;
use cf_domains::policies::{
    AcceptMessage, Actor, AnswerMessage, EditMessage, ModerateForum, Policy, RetagMessage, VoteMessage, VoteType,
};
use cf_domains::settings::{Options, QuoteByDefault};
use cf_domains::tags::Tag;
use cf_domains::threads::Thread;
use cf_domains::threads::tree::Node;
use jiff::Timestamp;
use serde::Serialize;

use crate::message_targets::shareable;
use crate::middlewares::context::Ctx;
use crate::views::subnav::NavLink;
use crate::views::threads::{
    author_highlights, format_score, format_score_details, format_score_title, is_original_poster, message_classes,
    score_details, score_str, score_title,
};
use crate::{helpers, paths};

pub mod versions;

#[cfg(test)]
mod tests;

const VOTING_RULES_URL: &str = "https://wiki.selfhtml.org/wiki/Hilfe:Forum/Bewertungsregeln";
const FLAG_MAIL: &str = "mailto:projekt@selfhtml.org";

#[derive(Template)]
#[template(path = "messages/_posting.html.j2")]
pub struct Posting<'a> {
    ctx: &'a Ctx,
    message: &'a Message,
    level: u8,
    classes: String,
    status: String,
    original_poster: bool,
    forum_plate: Option<ForumPlate<'a>>,
    tags: &'a [Tag],
    score: String,
    score_title: String,
    score_details: String,
    email: Option<&'a str>,
    homepage: Option<&'a str>,
    date: String,
    versions_url: Option<String>,
    moderation: Option<String>,
    problematic_site: Option<&'a str>,
    thumbnail: Option<String>,
    thumbnail_alt: &'a str,
    excerpt: Option<String>,
    content: Option<String>,
    permalink: String,
    current: bool,
    controls: bool,
    primary_actions: Vec<Control>,
    more_actions: Vec<Control>,
    voting: Voting,
    admin_actions: Vec<Control>,
    forum_links: Vec<NavLink>,
    return_to: &'a str,
    voting_rules_url: &'static str,
}

pub struct ForumPlate<'a> {
    name: &'a str,
    url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    pub label: &'static str,
    pub url: String,
    pub post: bool,
    pub confirm: bool,
    pub inline_answer: bool,
    pub primary: bool,
    pub active: bool,
    pub pressed: Option<bool>,
}

impl Control {
    fn link(label: &'static str, url: String) -> Self {
        Self {
            label,
            url,
            post: false,
            confirm: false,
            inline_answer: false,
            primary: false,
            active: false,
            pressed: None,
        }
    }

    fn post(label: &'static str, url: String) -> Self {
        Self {
            label,
            url,
            post: true,
            confirm: false,
            inline_answer: false,
            primary: false,
            active: false,
            pressed: None,
        }
    }

    fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self.active = pressed;
        self
    }

    fn confirmed(mut self) -> Self {
        self.confirm = true;
        self
    }

    fn inline_answer(mut self, inline: bool) -> Self {
        self.inline_answer = inline;
        self
    }

    fn primary(mut self) -> Self {
        self.primary = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoteButton {
    pub label: &'static str,
    pub pressed_title: &'static str,
    pub url: String,
    pub class: &'static str,
    pub pressed: bool,
}

impl VoteButton {
    pub fn title(&self) -> &'static str {
        if self.pressed { self.pressed_title } else { self.label }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Voting {
    pub accept: Option<VoteButton>,
    pub accepted_marker: bool,
    pub down: Option<VoteButton>,
    pub up: Option<VoteButton>,
}

impl Voting {
    pub fn is_empty(&self) -> bool {
        self.accept.is_none() && !self.accepted_marker && self.down.is_none() && self.up.is_none()
    }
}

#[derive(Debug, Serialize)]
pub struct VotingResult {
    pub score: String,
    pub score_title: String,
    pub score_details: String,
    pub vote: Option<&'static str>,
    pub accepted: bool,
    pub accept_url: String,
    pub user_score: String,
    pub message: &'static str,
}

pub fn voting_result(state: &VoteState, accept_url: String, message: &'static str) -> VotingResult {
    VotingResult {
        score: format_score(state.upvotes.into(), state.downvotes.into()),
        score_title: format_score_title(state.upvotes.into(), state.downvotes.into()),
        score_details: format_score_details(state.upvotes.into(), state.downvotes.into()),
        vote: match state.own_vote {
            Some(VoteType::Up) => Some("up"),
            Some(VoteType::Down) => Some("down"),
            None => None,
        },
        accepted: state.accepted,
        accept_url,
        user_score: helpers::number(&state.user_score),
        message,
    }
}

#[derive(Template)]
#[template(path = "messages/_nested.html.j2")]
pub struct NestedList<'a> {
    items: Vec<NestedItem<'a>>,
}

pub struct NestedItem<'a> {
    posting: Posting<'a>,
    children: Option<NestedList<'a>>,
}

pub struct PostingBuilder<'a> {
    ctx: &'a Ctx,
    thread: &'a Thread,
    forum: Option<&'a Forum>,
    settings: Arc<Options>,
    root: &'a Message,
    has_accepted: bool,
    active: i64,
    return_to: &'a str,
    actor: Actor<'a>,
    now: Timestamp,
    markdown: cf_markdown::Config,
    controls: bool,
    reduced_controls: bool,
    deleted_body: bool,
    fold_read: Option<&'a HashSet<i64>>,
}

impl<'a> PostingBuilder<'a> {
    pub fn new(ctx: &'a Ctx, thread: &'a Thread, root: &'a Message, active: i64, return_to: &'a str) -> Self {
        let forum = helpers::thread_forum(ctx, thread);
        let settings = forum.map_or_else(|| ctx.settings.clone(), |f| ctx.settings_for(f));

        Self {
            ctx,
            thread,
            forum,
            markdown: settings_markdown_config(&ctx.config, &settings),
            settings,
            root,
            has_accepted: thread.messages.iter().any(|m| m.flags.accepted),
            active,
            return_to,
            actor: ctx.actor(),
            now: Timestamp::now(),
            controls: true,
            reduced_controls: false,
            deleted_body: false,
            fold_read: None,
        }
    }

    pub fn without_controls(mut self) -> Self {
        self.controls = false;
        self
    }

    pub fn with_reduced_controls(mut self) -> Self {
        self.reduced_controls = true;
        self
    }

    pub fn with_deleted_body(mut self) -> Self {
        self.deleted_body = true;
        self
    }

    pub fn with_fold_read(mut self, read: Option<&'a HashSet<i64>>) -> Self {
        self.fold_read = read;
        self
    }

    pub fn posting(
        &self,
        message: &'a Message,
        parent: Option<&'a Message>,
        level: u8,
        with_plate: bool,
    ) -> Posting<'a> {
        let first = parent.is_none();
        let deleted = message.deleted;
        let show_body = !deleted || self.ctx.view_all_in(self.thread.forum_id) || self.deleted_body;

        let original_poster = !first && is_original_poster(self.root, message);
        let (mut classes, mut status) =
            message_classes(self.ctx, message, first, original_poster, first && self.has_accepted);

        if message.message_id == self.active {
            classes.push("active");
        }

        let weblog_article =
            message.parent_id.is_none() && self.forum.is_some_and(|forum| forum.r#type == ForumType::Blog);

        if weblog_article {
            classes.push("cf-weblog-article");
        }

        if self.thread.archived {
            classes.push("archived");
        } else if message.message_id != self.active
            && self.fold_read.is_some_and(|read| read.contains(&message.message_id))
        {
            classes.push("folded");
        }

        status.retain(|s| *s != "gelöscht");

        let email = if self.thread.archived || deleted {
            None
        } else {
            message.email.as_deref().filter(|e| !e.is_empty())
        };

        let forum_plate = match self.forum {
            Some(forum) if with_plate => Some(ForumPlate {
                name: &forum.short_name,
                url: paths::forum_url(self.ctx, Some(forum)),
            }),
            _ => None,
        };

        let edited = message.edit_author.as_deref().is_some_and(|a| !a.is_empty());
        let versions_url = if edited && (!deleted || self.ctx.view_all_in(self.thread.forum_id)) {
            Some(paths::message_action_url(
                &self.ctx.config,
                &self.ctx.url_flags,
                self.forum,
                self.thread,
                message.message_id,
                "versions",
            ))
        } else {
            None
        };

        let (primary_actions, more_actions, voting, admin_actions, forum_links) = if self.controls {
            (
                self.primary_actions(message),
                self.more_actions(message),
                self.voting(message),
                self.admin_actions(message),
                self.forum_links(message),
            )
        } else {
            Default::default()
        };

        Posting {
            ctx: self.ctx,
            message,
            level,
            classes: classes.join(" "),
            status: status.join(", "),
            original_poster,
            forum_plate,
            tags: &message.tags,
            score: score_str(message),
            score_title: score_title(message),
            score_details: score_details(message),
            email,
            homepage: message.homepage.as_deref().and_then(helpers::web_url),
            date: helpers::posting_date_post(self.ctx, &message.created_at),
            versions_url,
            moderation: moderation_text(message),
            problematic_site: if show_body {
                message.problematic_site.as_deref().and_then(helpers::web_url)
            } else {
                None
            },
            thumbnail: if show_body && weblog_article {
                domain_paths::thumbnail_url(&self.ctx.config, message)
            } else {
                None
            },
            thumbnail_alt: message.thumbnail_alt.as_deref().unwrap_or_default(),
            excerpt: if show_body {
                message.excerpt.as_deref().filter(|e| !e.is_empty()).map(|excerpt| {
                    render_body(
                        self.ctx,
                        &self.markdown,
                        message,
                        excerpt,
                        level,
                        &format!("m{}-e", message.message_id),
                    )
                })
            } else {
                None
            },
            content: if show_body {
                Some(render_body(
                    self.ctx,
                    &self.markdown,
                    message,
                    &message.content,
                    level,
                    &format!("m{}", message.message_id),
                ))
            } else {
                None
            },
            permalink: self.permalink(message),
            current: message.message_id == self.active,
            controls: self.controls,
            primary_actions,
            more_actions,
            voting,
            admin_actions,
            forum_links,
            return_to: self.return_to,
            voting_rules_url: VOTING_RULES_URL,
        }
    }

    pub fn answers(&self, node: &Node<'a>) -> Option<NestedList<'a>> {
        if node.children.is_empty() {
            return None;
        }

        Some(NestedList {
            items: node
                .children
                .iter()
                .map(|child| NestedItem {
                    posting: self.posting(child.message, Some(node.message), 3, false),
                    children: self.answers(child),
                })
                .collect(),
        })
    }

    fn blog(&self) -> Option<&'a Forum> {
        if self.ctx.is_blog { self.forum } else { None }
    }

    fn permalink(&self, message: &Message) -> String {
        if self.deleted_body && message.deleted {
            return paths::with_params(
                &domain_paths::message_url(&self.ctx.config, self.forum, self.thread, message.message_id),
                &self.ctx.url_flags,
                &[("view_all", Some("yes"))],
            );
        }

        match self.blog() {
            Some(forum) => paths::blog_comment_url(self.ctx, forum, self.thread, message.message_id),
            None => paths::message_url(self.ctx, self.forum, self.thread, message.message_id),
        }
    }

    fn message_action_url(&self, message: &Message, action: &str) -> String {
        let config = &self.ctx.config;
        let blog = self.blog().and_then(|forum| {
            domain_paths::blog_message_action_url(config, forum, self.thread, message.message_id, action)
        });

        blog.unwrap_or_else(|| {
            domain_paths::message_action_url(config, self.forum, self.thread, message.message_id, action)
        })
    }

    fn message_action(&self, message: &Message, action: &str) -> String {
        paths::with_params(&self.message_action_url(message, action), &self.ctx.url_flags, &[])
    }

    fn thread_action(&self, action: &str) -> String {
        paths::thread_action_url(&self.ctx.config, &self.ctx.url_flags, self.forum, self.thread, action)
    }

    fn signed_in(&self) -> bool {
        self.ctx.current_user.is_some()
    }

    fn owns(&self, message: &Message) -> bool {
        self.actor.owns(message)
    }

    fn markable(&self, message: &Message) -> bool {
        (!message.deleted && !self.root.deleted) || self.ctx.view_all_in(self.thread.forum_id)
    }

    fn parent_subscribed(&self, message: &Message) -> bool {
        let mut parent_id = message.parent_id;

        while let Some(id) = parent_id {
            let Some(parent) = self.thread.messages.iter().find(|m| m.message_id == id) else {
                return false;
            };

            if parent.is_subscribed {
                return true;
            }

            parent_id = parent.parent_id;
        }

        false
    }

    fn may_answer(&self, message: &Message) -> bool {
        self.forum
            .is_some_and(|f| AnswerMessage::new(self.actor, f, self.thread, message).allowed())
    }

    fn may_edit(&self, message: &Message) -> bool {
        self.forum.is_some_and(|f| {
            EditMessage::new(self.actor, f, self.thread, message, &self.settings)
                .now(self.now)
                .allowed()
        })
    }

    fn may_retag(&self, message: &Message) -> bool {
        self.forum.is_some_and(|f| {
            RetagMessage::new(self.actor, f, self.thread, message, &self.settings)
                .now(self.now)
                .allowed()
        })
    }

    fn may_vote(&self, message: &Message, vote_type: VoteType) -> bool {
        self.forum
            .is_some_and(|f| VoteMessage::new(self.actor, f, self.thread, message, vote_type).allowed())
    }

    fn may_accept(&self, message: &Message) -> bool {
        self.forum
            .is_some_and(|f| AcceptMessage::new(self.actor, f, self.thread, message).allowed())
    }

    fn may_share(&self, message: &Message) -> bool {
        self.forum.is_some_and(|f| shareable(f, message))
    }

    fn may_moderate(&self) -> bool {
        self.forum.is_some_and(|f| ModerateForum::new(self.actor, f).allowed())
    }

    fn primary_actions(&self, message: &Message) -> Vec<Control> {
        let mut links = Vec::new();

        if self.may_answer(message) {
            links.push(
                Control::link("Antworten", self.message_action(message, "new"))
                    .inline_answer(true)
                    .primary(),
            );

            if self.settings.quote_by_default == Some(QuoteByDefault::Button) {
                links.push(
                    Control::link(
                        "Mit Zitat antworten",
                        paths::with_params(
                            &self.message_action_url(message, "new"),
                            &self.ctx.url_flags,
                            &[("with_quote", Some("yes"))],
                        ),
                    )
                    .inline_answer(true),
                );
            }
        }

        if self.may_edit(message) {
            links.push(Control::link("Bearbeiten", self.message_action(message, "edit")));
        }

        links
    }

    fn more_actions(&self, message: &Message) -> Vec<Control> {
        let mut links = Vec::new();

        if self.signed_in() && message.user_id.is_some() && !self.owns(message) {
            links.push(Control::link("Nachricht an den Autor", paths::new_mail_url(self.ctx, message.message_id)));
        }

        if self.may_share(message) {
            links.push(Control::link("Teilen", self.message_action(message, "share")));
        }

        if self.reduced_controls {
            return links;
        }

        if self.may_retag(message) {
            links.push(Control::link("Tags neu vergeben", self.message_action(message, "retag")));
        }

        let flag_url = if self.thread.archived {
            FLAG_MAIL.to_owned()
        } else {
            self.message_action(message, "flag")
        };
        links.push(Control::link("Beitrag melden", flag_url));
        links.extend(self.user_actions(message));

        links
    }

    fn user_actions(&self, message: &Message) -> Vec<Control> {
        if !self.signed_in() || self.reduced_controls {
            return Vec::new();
        }

        let mut actions = vec![];
        let markable = self.markable(message);

        if !self.thread.archived && markable {
            actions.push(Control::post("markiere Beitrag als ungelesen", self.message_action(message, "unread")));
        }

        if markable || message.is_interesting {
            let action = if message.is_interesting {
                "boring"
            } else {
                "interesting"
            };
            actions.push(
                Control::post("Beitrag als interessant markieren", self.message_action(message, action))
                    .pressed(message.is_interesting),
            );
        }

        if !self.thread.archived && !self.parent_subscribed(message) && (markable || message.is_subscribed) {
            let action = if message.is_subscribed {
                "unsubscribe"
            } else {
                "subscribe"
            };
            actions.push(
                Control::post("Baum abonnieren", self.message_action(message, action)).pressed(message.is_subscribed),
            );
        }

        actions
    }

    fn voting(&self, message: &Message) -> Voting {
        let accept = if self.may_accept(message) {
            let action = if message.flags.accepted { "unaccept" } else { "accept" };

            Some(VoteButton {
                label: "Als Lösung akzeptieren",
                pressed_title: "Als Lösung akzeptiert – erneut klicken zum Zurücknehmen",
                url: self.message_action(message, action),
                class: "accept",
                pressed: message.flags.accepted,
            })
        } else {
            None
        };

        let down = if self.may_vote(message, VoteType::Down) {
            Some(VoteButton {
                label: "negativ bewerten",
                pressed_title: "negativ bewertet – erneut klicken zum Zurücknehmen",
                url: self.message_action(message, "downvote"),
                class: "vote-down",
                pressed: message.own_vote == Some(VoteType::Down),
            })
        } else {
            None
        };

        let up = if self.may_vote(message, VoteType::Up) {
            Some(VoteButton {
                label: "positiv bewerten",
                pressed_title: "positiv bewertet – erneut klicken zum Zurücknehmen",
                url: self.message_action(message, "upvote"),
                class: "vote-up",
                pressed: message.own_vote == Some(VoteType::Up),
            })
        } else {
            None
        };

        Voting {
            accepted_marker: accept.is_none() && message.flags.accepted,
            accept,
            down,
            up,
        }
    }

    fn admin_actions(&self, message: &Message) -> Vec<Control> {
        if !self.ctx.view_all_in(self.thread.forum_id) || !self.may_moderate() {
            return Vec::new();
        }

        let mut actions = Vec::new();
        let archived = self.thread.archived;

        if message.parent_id.is_none() && !self.reduced_controls {
            if !archived {
                let action = if self.thread.sticky { "unsticky" } else { "sticky" };
                actions.push(Control::post("Thread anpinnen", self.thread_action(action)).pressed(self.thread.sticky));
            }

            actions.push(Control::link("Thread verschieben", self.thread_action("move")));

            if !archived {
                let no_archive = self.thread.flags.no_archive;
                let action = if no_archive { "do-archive" } else { "no-archive" };
                actions.push(Control::post("Thread nicht archivieren", self.thread_action(action)).pressed(no_archive));
            }
        }

        if message.deleted {
            actions.push(
                Control::post("diesen Beitrag wiederherstellen", self.message_action(message, "restore")).confirmed(),
            );
        } else {
            actions.push(Control::link("diesen Beitrag löschen", self.message_action(message, "delete")));
        }

        if archived {
            return actions;
        }

        if message.flags.no_answer() {
            actions.push(
                Control::post("Antworten auf diesen Beitrag verbieten", self.message_action(message, "answer"))
                    .pressed(true)
                    .confirmed(),
            );
        } else {
            actions.push(
                Control::link("Antworten auf diesen Beitrag verbieten", self.message_action(message, "no-answer"))
                    .pressed(false),
            );
        }

        if message.parent_id.is_some() && !self.reduced_controls {
            actions.push(Control::link("Thread teilen", self.message_action(message, "split")));
        }

        actions
    }

    fn forum_links(&self, message: &Message) -> Vec<NavLink> {
        if self.reduced_controls {
            return Vec::new();
        }

        let ctx = self.ctx;
        let mut links = vec![
            NavLink::new("Übersicht", paths::root_url(ctx)),
            NavLink::new("alle Foren", paths::forum_url(ctx, None)),
        ];

        if let Some(forum) = self.forum {
            links.push(NavLink::new(forum.name.clone(), paths::forum_url(ctx, Some(forum))));
        }

        if !self.signed_in() {
            links.push(NavLink::nofollow("anmelden", paths::login_url(ctx)));
            links.push(NavLink::nofollow("Benutzerkonto erstellen", paths::new_registration_url(ctx)));
        }

        if self.may_moderate() {
            let message_url = domain_paths::message_url(&ctx.config, self.forum, self.thread, message.message_id);

            let link = if ctx.view_all_in(self.thread.forum_id) {
                // a deleted message is gone in the normal view
                let url = if message.deleted {
                    paths::with_params(
                        &domain_paths::forum_url(&ctx.config, self.forum),
                        &ctx.url_flags,
                        &[("view_all", None)],
                    )
                } else {
                    paths::with_params(&message_url, &ctx.url_flags, &[("view_all", None)])
                };

                NavLink::nofollow("Administrator-Ansicht deaktivieren", url)
            } else {
                NavLink::nofollow(
                    "Administrator-Ansicht",
                    paths::with_params(&message_url, &ctx.url_flags, &[("view_all", Some("yes"))]),
                )
            };

            links.push(link);
        }

        links
    }
}

pub fn render_body(
    ctx: &Ctx,
    markdown: &cf_markdown::Config,
    message: &Message,
    text: &str,
    level: u8,
    doc_id: &str,
) -> String {
    match message.format {
        MessageFormat::Html => text.to_owned(),
        MessageFormat::Markdown | MessageFormat::MarkdownBlog => {
            render_markdown(ctx, markdown, message, text, level, doc_id)
        }

        MessageFormat::Cforum => {
            let legacy = cf_markdown::legacy::to_markdown(text, &markdown.base);
            render_markdown(ctx, markdown, message, &legacy, level, doc_id)
        }
    }
}

fn render_markdown(
    ctx: &Ctx,
    markdown: &cf_markdown::Config,
    message: &Message,
    text: &str,
    level: u8,
    doc_id: &str,
) -> String {
    let config = cf_markdown::Config {
        html: message.format == MessageFormat::MarkdownBlog,
        header_start_index: level + 1,
        ..markdown.clone()
    };

    render_with_mentions(ctx, &config, text, doc_id, &message.flags.mentions)
}

pub fn preview_html(ctx: &Ctx, content: &str, mentions: &[(String, i64, bool)]) -> String {
    render_with_mentions(ctx, &markdown_config(ctx), content, "preview", mentions)
}

pub fn preview_article_html(ctx: &Ctx, text: &str, doc_id: &str, mentions: &[(String, i64, bool)]) -> String {
    let mut config = markdown_config(ctx);
    config.html = true;
    config.header_start_index = 3;

    render_with_mentions(ctx, &config, text, doc_id, mentions)
}

fn render_with_mentions(
    ctx: &Ctx,
    config: &cf_markdown::Config,
    text: &str,
    doc_id: &str,
    mentions: &[(String, i64, bool)],
) -> String {
    let highlights = mentions
        .iter()
        .map(|(name, user_id, _)| mention_highlights(ctx, *user_id, name))
        .collect::<Vec<_>>();

    let mentions = mentions
        .iter()
        .zip(&highlights)
        .map(|((name, user_id, _), (classes, status))| cf_markdown::Mention {
            name,
            user_id: *user_id,
            classes,
            status,
        })
        .collect::<Vec<_>>();

    cf_markdown::render(text, config, Some(doc_id), &mentions)
}

pub fn markdown_config(ctx: &Ctx) -> cf_markdown::Config {
    settings_markdown_config(&ctx.config, &ctx.settings)
}

fn mention_highlights(ctx: &Ctx, user_id: i64, name: &str) -> (String, String) {
    let highlights = author_highlights(ctx, Some(user_id), name);
    let mut classes = vec![];
    let mut status = vec![];

    if highlights.own {
        classes.push(".highlighted-self");
        status.push("Sie selbst");
    }

    if highlights.highlighted {
        classes.push(".highlighted-user");
        status.push("hervorgehobener Autor");
    }

    if highlights.suspicious {
        classes.push(".suspicious");
        status.push("Name enthält ungewöhnliche Zeichen");
    }

    (classes.join(" "), status.join(", "))
}

fn moderation_text(message: &Message) -> Option<String> {
    let reason = message.flags.reason.as_deref().filter(|r| !r.is_empty())?;
    let reason = match Reason::parse_public(reason) {
        Some(known) => known.label(),
        None => reason,
    };

    if message.deleted {
        Some(format!("Dieser Beitrag wurde gelöscht: {reason}"))
    } else {
        Some(format!("Dieser Beitrag wurde gesperrt: {reason}"))
    }
}
