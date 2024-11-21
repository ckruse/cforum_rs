use askama::Template;
use cf_core::config::Config;
use cf_domains::forums::Forum;
use cf_domains::messages::Message;
use cf_domains::settings::SortOrder;
use cf_domains::tags::Tag;
use cf_domains::threads::Thread;
use cf_domains::threads::tree::{self, Node};

use crate::middlewares::context::{Ctx, UrlFlags};
use crate::{helpers, paths};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub url: String,
    pub label: &'static str,
    pub icon: &'static str,
    pub get: bool,
}

impl Action {
    fn post(url: String, label: &'static str, icon: &'static str) -> Self {
        Self {
            url,
            label,
            icon,
            get: false,
        }
    }

    fn get(url: String, label: &'static str, icon: &'static str) -> Self {
        Self {
            url,
            label,
            icon,
            get: true,
        }
    }
}

#[derive(Template)]
#[template(path = "threads/_thread.html.j2")]
pub struct ThreadView<'a> {
    ctx: &'a Ctx,
    thread: &'a Thread,
    classes: String,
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
    thread: &'a Thread,
    message: &'a Message,
    first: bool,
    classes: String,
    status: String,
    show_subject: bool,
    original_poster: bool,
    tags: &'a [Tag],
    score: i32,
    score_title: String,
    count: Option<usize>,
    forum_plate: Option<&'a Forum>,
    message_actions: Vec<Action>,
    thread_actions: Vec<Action>,
    page: i64,
    forum_slug: &'a str,
    children: Option<MessageTree<'a>>,
}

struct HeaderContext<'a> {
    thread: &'a Thread,
    forum: Option<&'a Forum>,
    root: &'a Message,
    has_accepted: bool,
}

pub struct ThreadListBuilder<'a> {
    ctx: &'a Ctx,
    page: i64,
    forum_slug: &'a str,
}

impl<'a> ThreadListBuilder<'a> {
    pub fn new(ctx: &'a Ctx, page: i64) -> Self {
        let forum_slug = ctx.current_forum.as_ref().map_or("all", |f| f.slug.as_str());

        Self { ctx, page, forum_slug }
    }

    pub fn thread(&self, thread: &'a Thread) -> Option<ThreadView<'a>> {
        let settings = &self.ctx.settings;
        let tree = thread.tree(settings.sort_messages.unwrap_or(SortOrder::Ascending))?;

        let open = self.ctx.current_user.is_none()
            || self.ctx.view_all()
            || tree::is_open(
                thread.open_state,
                settings.open_close_default,
                settings.open_close_close_when_read == Some(true),
                tree.all_read(),
            );

        let hctx = HeaderContext {
            thread,
            forum: self.ctx.visible_forums.iter().find(|f| f.forum_id == thread.forum_id),
            root: tree.message,
            has_accepted: thread.messages.iter().any(|m| m.flags.accepted),
        };

        let mut root = self.header(&hctx, &tree, None, false, open);
        root.count = Some(tree.count());

        if self.ctx.current_forum.is_none() {
            root.forum_plate = hctx.forum;
        }

        if self.ctx.view_all() {
            root.thread_actions = admin_thread_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, thread);
        } else if self.ctx.current_user.is_some() {
            root.thread_actions = thread_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, thread, open);
        }

        let mut classes = Vec::new();
        if thread.sticky {
            classes.push("sticky");
        }
        if thread.flags.no_archive {
            classes.push("no-archive");
        }
        if !open {
            classes.push("closed");
        }

        if !open && !tree.children.is_empty() {
            if !root.status.is_empty() {
                root.status.push_str(", ");
            }

            root.status.push_str("Thread zugeklappt, Antworten ausgeblendet");
        }

        Some(ThreadView {
            ctx: self.ctx,
            thread,
            classes: classes.join(" "),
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

        let children = (with_children && !node.children.is_empty()).then(|| MessageTree {
            nodes: node
                .children
                .iter()
                .map(|child| self.header(hctx, child, Some(message), parent_subscribed || message.is_subscribed, true))
                .collect(),
        });

        let message_actions = if self.ctx.view_all() {
            admin_message_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, hctx.thread, message)
        } else if self.ctx.current_user.is_some() {
            message_actions(&self.ctx.config, &self.ctx.url_flags, hctx.forum, hctx.thread, message, parent_subscribed)
        } else {
            vec![]
        };

        let original_poster = !first && is_original_poster(hctx.root, message);
        let (classes, status) = self.classes(hctx, message, first, original_poster);

        Header {
            ctx: self.ctx,
            thread: hctx.thread,
            message,
            first,
            classes,
            status,
            show_subject,
            original_poster,
            tags,
            score: message.upvotes - message.downvotes,
            score_title: score_title(message),
            count: None,
            forum_plate: None,
            message_actions,
            thread_actions: vec![],
            page: self.page,
            forum_slug: self.forum_slug,
            children,
        }
    }

    fn classes(
        &self,
        hctx: &HeaderContext<'a>,
        message: &Message,
        first: bool,
        original_poster: bool,
    ) -> (String, String) {
        let settings = &self.ctx.settings;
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

        if settings.mark_suspicious == Some(true) && is_suspicious(&message.author) {
            classes.push("suspicious");
            status.push("Name enthält ungewöhnliche Zeichen");
        }

        if settings.highlight_self == Some(true)
            && let Some(user) = self.ctx.current_user.as_ref()
            && message.user_id == Some(user.user_id)
        {
            classes.push("highlighted-self");
            status.push("eigener Beitrag");
        }

        let author = message.author.trim().to_lowercase();
        if settings
            .highlighted_users
            .iter()
            .any(|u| u.trim().to_lowercase() == author)
        {
            classes.push("highlighted-user");
            status.push("hervorgehobener Autor");
        }

        if original_poster {
            status.push("vom Thread-Ersteller");
        }

        if first && hctx.has_accepted {
            classes.push("has-accepted-answer");
        }

        if message.flags.accepted {
            classes.push("accepted-answer");
            status.push("akzeptierte Antwort");
        }

        (classes.join(" "), status.join(", "))
    }
}

pub fn thread_actions(
    config: &Config,
    flags: &UrlFlags,
    forum: Option<&Forum>,
    thread: &Thread,
    open: bool,
) -> Vec<Action> {
    vec![
        if open {
            Action::post(
                paths::thread_action_url(config, flags, forum, thread, "close"),
                "Thread schließen",
                "svg-folder-open",
            )
        } else {
            Action::post(
                paths::thread_action_url(config, flags, forum, thread, "open"),
                "Thread öffnen",
                "svg-folder-closed",
            )
        },
        Action::post(paths::thread_action_url(config, flags, forum, thread, "hide"), "Thread ausblenden", "svg-remove"),
        Action::post(
            paths::thread_action_url(config, flags, forum, thread, "mark-read"),
            "Thread gelesen markieren",
            "svg-check-mark",
        ),
    ]
}

pub fn admin_thread_actions(config: &Config, flags: &UrlFlags, forum: Option<&Forum>, thread: &Thread) -> Vec<Action> {
    vec![
        if thread.sticky {
            Action::post(
                paths::thread_action_url(config, flags, forum, thread, "unsticky"),
                "Dieser Thread ist zur Zeit angepinnt. Löse ihn.",
                "svg-sticky",
            )
        } else {
            Action::post(
                paths::thread_action_url(config, flags, forum, thread, "sticky"),
                "Dieser Thread ist zur Zeit nicht angepinnt. Pinne ihn an.",
                "svg-sticky",
            )
        },
        Action::get(
            paths::thread_action_url(config, flags, forum, thread, "move"),
            "Bewege diesen Thread in ein anderes Forum.",
            "svg-move-thread",
        ),
        if thread.flags.no_archive {
            Action::post(
                paths::thread_action_url(config, flags, forum, thread, "do-archive"),
                "Dieser Thread wird zur Zeit nicht archiviert. Archivierung wieder einschalten.",
                "svg-do-archive",
            )
        } else {
            Action::post(
                paths::thread_action_url(config, flags, forum, thread, "no-archive"),
                "Dieser Thread wird zur Zeit archiviert. Archivierung ausschalten.",
                "svg-no-archive",
            )
        },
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
    let mut actions = vec![if message.is_interesting {
        Action::post(
            paths::message_action_url(config, flags, forum, thread, message.message_id, "boring"),
            "Nicht mehr interessant",
            "svg-mark-boring",
        )
    } else {
        Action::post(
            paths::message_action_url(config, flags, forum, thread, message.message_id, "interesting"),
            "Interessant markieren",
            "svg-mark-interesting",
        )
    }];

    if !parent_subscribed {
        actions.push(if message.is_subscribed {
            Action::post(
                paths::message_action_url(config, flags, forum, thread, message.message_id, "unsubscribe"),
                "Abonnement beenden",
                "svg-unsubscribe",
            )
        } else {
            Action::post(
                paths::message_action_url(config, flags, forum, thread, message.message_id, "subscribe"),
                "Abonnieren",
                "svg-subscribe",
            )
        });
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

    actions.push(if message.flags.no_answer() {
        Action::post(
            paths::message_action_url(config, flags, forum, thread, message.message_id, "answer"),
            "antworten auf diesen Beitrag erlauben",
            "no-answer",
        )
    } else {
        Action::get(
            paths::message_action_url(config, flags, forum, thread, message.message_id, "no-answer"),
            "antworten auf diesen Beitrag verbieten",
            "do-answer",
        )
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

fn is_suspicious(author: &str) -> bool {
    author.chars().any(|c| !('\u{20}'..='\u{ff}').contains(&c))
}

fn is_original_poster(root: &Message, message: &Message) -> bool {
    match (root.user_id, message.user_id) {
        (Some(root_id), Some(id)) => root_id == id,
        (None, None) => root
            .uuid
            .as_deref()
            .is_some_and(|uuid| !uuid.is_empty() && message.uuid.as_deref() == Some(uuid)),
        _ => false,
    }
}

fn score_title(message: &Message) -> String {
    let score = message.upvotes - message.downvotes;

    if message.upvotes + message.downvotes == 0 {
        "Bewertung: –".to_owned()
    } else if score == 0 {
        "Bewertung: ±0".to_owned()
    } else if score > 0 {
        format!("Bewertung: +{score}")
    } else {
        format!("Bewertung: −{}", score.unsigned_abs())
    }
}
