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
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::forums::Forum;
use cf_domains::messages::create::{self, CreateOptions};
use cf_domains::page_cache::CachePolicy;
use cf_domains::policies::{CreateTag, Policy};
use cf_domains::settings::{SortOrder, StandardView};
use cf_domains::threads::create::create_thread;
use cf_domains::threads::moderation;
use cf_domains::threads::on_this_day::{self, OnThisDay};
use cf_domains::{AppState, accounts, paths as domain_paths, tags, threads};
use cf_web_base::form::Form;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink, hit_post_limit};
use crate::message_input::{MessageInput, normalize_tags};
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::Ctx;
use crate::middlewares::thread_slug::{MessageId, ThreadSlug};
use crate::return_url::ReturnTo;
use crate::spam::{self, FormCheck};
use crate::thread_queries::base_query;
use crate::url_flags::UrlFlags;
use crate::view_options::{ViewOptions, readmode_str};
use crate::views::layout::ThreadFeeds;
use crate::views::message::{NestedList, Posting, PostingBuilder, preview_html};
use crate::views::posting_form::{PostingFormFields, PostingLimits};
use crate::views::subnav::{self, PageNav, Subnav};
use crate::views::threads::{Params, ThreadListBuilder, ThreadView, TreeOptions, list_title, order_links, read_toggle};
use crate::{identity, page_cache, paths, robots, url_rewrite};

mod share;
mod utils;

pub use share::share;
use utils::{
    ModerateThreadAction, PersonalThreadAction, auto_open_state, check_create_access, list_base_url, list_query,
    live_list, mark_shown_read, move_page, move_targets, new_thread_form, target_forum,
};

struct NavLink {
    label: &'static str,
    url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "threads/index.html.j2")]
struct ListTpl<'a> {
    ctx: Ctx,
    title: String,
    canonical: String,
    threads: Vec<ThreadView<'a>>,
    page_links: Vec<PageLink>,
    show_archive_hint: bool,
    refresh: Option<i64>,
    subnav: Subnav,
    live: LiveList,
    on_this_day: Option<Arc<OnThisDay>>,
}

struct LiveList {
    topic: String,
    entry: String,
    insert: &'static str,
    move_up: bool,
}

#[debug_handler]
pub async fn index(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Query(params): Query<Params>,
) -> Result<Response, WebError> {
    list_threads(state, ctx, vopts, params, false).await
}

#[debug_handler]
pub async fn unanswered(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Query(params): Query<Params>,
) -> Result<Response, WebError> {
    list_threads(state, ctx, vopts, params, true).await
}

async fn list_threads(
    state: AppState,
    ctx: Ctx,
    vopts: ViewOptions,
    params: Params,
    unanswered: bool,
) -> Result<Response, WebError> {
    let order = vopts.order(&ctx).or(ctx.settings.sort_threads);
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let user_id = ctx.current_user.as_ref().map(|u| u.user_id);
    let hide_read_setting = ctx.settings.hide_read_threads.unwrap_or_default();
    let use_paging = ctx.settings.use_paging.unwrap_or(true);

    let per_page = if use_paging {
        Some(ctx.settings.pagination.unwrap_or(threads::DEFAULT_THREADS_LIMIT))
    } else {
        None
    };

    let thread_page = list_query(&ctx, params.unread, unanswered, order)
        .fetch_page(page, per_page, &state.pool)
        .await?;

    let Some(thread_page) = thread_page else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);

    let on_this_day = if ctx.current_forum.is_none()
        && !unanswered
        && !params.unread
        && page == 1
        && ctx.settings.show_on_this_day.unwrap_or(true)
    {
        state.on_this_day().await
    } else {
        None
    };

    let base_url = list_base_url(&ctx, unanswered);
    let flags = &ctx.url_flags;

    let unread_param = if params.unread { Some("yes") } else { None };
    let current_url = helpers::page_url(&base_url, flags, &[("unread", unread_param)], page);
    let canonical = helpers::page_url(&base_url, &UrlFlags::default(), &[("unread", unread_param)], page);

    let builder = ThreadListBuilder::new(&ctx, &current_url);
    let thread_views = thread_page
        .threads
        .iter()
        .filter_map(|thread| builder.thread(thread))
        .collect();

    let subnav = Subnav::build(
        &ctx,
        PageNav {
            forum_current: !unanswered && !params.unread,
            sort_links: order_links(order, user_id, page, &base_url, flags),
            view_all_base: Some(canonical.clone()),
            archive: true,
            mark_all_read: if user_id.is_some() && !thread_page.threads.is_empty() {
                Some(page)
            } else {
                None
            },
            read_toggle: read_toggle(user_id, hide_read_setting, &base_url, flags, &ctx, &params),
            readmode_toggle: None,
            actions: Vec::new(),
        },
    );

    let response = ListTpl {
        ctx: ctx.clone(),
        title: list_title(&ctx, &params, unanswered),
        canonical,
        threads: thread_views,
        page_links: if use_paging {
            helpers::pagination(
                page,
                thread_page.pages,
                &base_url,
                flags,
                &[("unread", if params.unread { Some("yes") } else { None })],
            )
        } else {
            vec![]
        },
        show_archive_hint: !use_paging || page >= thread_page.pages,
        refresh: ctx.settings.autorefresh.filter(|minutes| *minutes > 0),
        live: live_list(&ctx, &vopts, order, params.unread, unanswered, page),
        subnav,
        on_this_day: on_this_day.clone(),
    }
    .into_response();

    let ttl = match &on_this_day {
        Some(on_this_day) => page_cache::DEFAULT_TTL.min(on_this_day::until_midnight(on_this_day.date)),
        None => page_cache::DEFAULT_TTL,
    };

    let policy = CachePolicy {
        ttl: Some(ttl),
        max_age: None,
    };

    Ok(page_cache::cacheable(&ctx, response, policy))
}

#[derive(Debug, Deserialize)]
pub struct EntryParams {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub unread: bool,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub unanswered: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NewThreadParams {
    #[serde(rename = "message[subject]", alias = "subject")]
    pub subject: String,
    #[serde(rename = "message[problematic_site]", alias = "problematic_site")]
    pub problematic_site: String,
    #[serde(rename = "message[tags][]", alias = "tags")]
    pub tags: Vec<String>,
}

#[debug_handler]
pub async fn entry(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    Path(thread_id): Path<i64>,
    Query(params): Query<EntryParams>,
) -> Result<Response, WebError> {
    let order = vopts.order(&ctx).or(ctx.settings.sort_threads);
    let Ok(page) = vopts.page() else {
        return Err(WebError::NotFound);
    };

    let thread = list_query(&ctx, params.unread, params.unanswered, order)
        .thread_id(thread_id)
        .fetch_optional(&state.pool)
        .await?;

    let Some(thread) = thread else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };

    let unread_param = if params.unread { Some("yes") } else { None };
    let current_url = helpers::page_url(
        &list_base_url(&ctx, params.unanswered),
        &ctx.url_flags,
        &[("unread", unread_param)],
        page.unwrap_or(1),
    );

    let Some(view) = ThreadListBuilder::new(&ctx, &current_url).thread(&thread) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };

    Ok(([(header::CACHE_CONTROL, "private, no-cache")], view).into_response())
}

#[derive(Template, WebTemplate)]
#[template(path = "messages/show.html.j2")]
struct ShowTpl<'a> {
    ctx: Ctx,
    thread_id: i64,
    canonical: String,
    title: String,
    heading_author: &'a str,
    heading_title: &'a str,
    archived: bool,
    thread_view: bool,
    fold: bool,
    mark_read_url: Option<String>,
    posting: Posting<'a>,
    answers: Option<NestedList<'a>>,
    tree: ThreadView<'a>,
    skip_links: Vec<NavLink>,
    subnav: Subnav,
    thread_feeds: Option<ThreadFeeds>,
}

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    headers: HeaderMap,
    ThreadSlug(slug): ThreadSlug,
    MessageId(mid): MessageId,
) -> Result<Response, WebError> {
    let thread = base_query(&ctx)
        .slug(slug)
        .message_id(mid)
        .hide_invisible(false)
        .with_tags(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    let sort_order = ctx.settings.sort_messages.unwrap_or(SortOrder::Ascending);
    let mode = vopts
        .readmode(&ctx)
        .or(ctx.settings.standard_view)
        .unwrap_or(StandardView::NestedView);

    let shown_ids = {
        let tree = thread.tree(sort_order).ok_or(WebError::NotFound)?;
        let node = tree.find(mid).ok_or(WebError::NotFound)?;

        match mode {
            StandardView::ThreadView => vec![node.message.message_id],
            StandardView::NestedView => tree.message_ids(),
        }
    };

    let forum = helpers::thread_forum(&ctx, &thread);

    if ctx
        .current_forum
        .as_deref()
        .is_none_or(|f| f.forum_id != thread.forum_id)
    {
        let url = paths::message_url(&ctx, forum, &thread, mid);
        return Ok(helpers::redirect(StatusCode::MOVED_PERMANENTLY, &url));
    }

    let nested = mode == StandardView::NestedView && ctx.current_user.is_some();
    let fold = nested && ctx.settings.fold_read_nested == Some(true);
    let mark_via_js = nested && ctx.settings.mark_nested_read_via_js == Some(true);

    let read_before: Option<HashSet<i64>> = if fold {
        Some(
            thread
                .messages
                .iter()
                .filter(|m| m.is_read)
                .map(|m| m.message_id)
                .collect(),
        )
    } else {
        None
    };

    if let Some(user) = ctx.current_user.as_ref()
        && !thread.archived
        && !mark_via_js
        && !helpers::is_js_fetch(&headers)
    {
        mark_shown_read(&state, &ctx, user.user_id, &thread, &shown_ids).await?;
    }

    let tree = thread.tree(sort_order).ok_or(WebError::NotFound)?;
    let node = tree.find(mid).ok_or(WebError::NotFound)?;
    let message = node.message;

    let message_url = domain_paths::message_url(&ctx.config, forum, &thread, mid);
    let return_to = paths::with_params(&message_url, &ctx.url_flags, &[]);

    let link_rm = if ctx.current_user.is_some() {
        vopts.readmode_from_query()
    } else {
        None
    };

    let tree_builder = ThreadListBuilder::new(&ctx, &return_to);
    let tree_view = tree_builder
        .message_tree(
            &thread,
            TreeOptions {
                active: mid,
                mode,
                rm: link_rm,
            },
        )
        .ok_or(WebError::NotFound)?;

    let posting_builder =
        PostingBuilder::new(&ctx, &thread, tree.message, mid, &return_to).with_fold_read(read_before.as_ref());
    let (posting, answers, shown) = match mode {
        StandardView::ThreadView => {
            let parent = message
                .parent_id
                .and_then(|id| thread.messages.iter().find(|m| m.message_id == id));

            (posting_builder.posting(message, parent, 3, true), None, message)
        }

        StandardView::NestedView => {
            (posting_builder.posting(tree.message, None, 2, true), posting_builder.answers(&tree), tree.message)
        }
    };

    let mut skip_links = Vec::new();

    if mode == StandardView::NestedView {
        skip_links.push(NavLink {
            label: "Zu den Beiträgen",
            url: "#postings".to_owned(),
        });

        if mid != tree.message.message_id {
            skip_links.push(NavLink {
                label: "Zum aktuellen Beitrag",
                url: format!("#m{mid}"),
            });
        }
    } else {
        skip_links.push(NavLink {
            label: "Zum Thread-Baum",
            url: "#thread-tree".to_owned(),
        });
    }

    let (toggle_label, toggle_mode) = match mode {
        StandardView::ThreadView => ("Nested-Ansicht", StandardView::NestedView),
        StandardView::NestedView => ("Thread-Ansicht", StandardView::ThreadView),
    };

    // a deleted message is gone in the normal view
    let view_all_base = if ctx.view_all_in(thread.forum_id) && message.deleted {
        domain_paths::forum_url(&ctx.config, forum)
    } else {
        message_url.clone()
    };

    let subnav = Subnav::build(
        &ctx,
        PageNav {
            readmode_toggle: Some(subnav::NavLink::nofollow(
                toggle_label,
                paths::with_params(&message_url, &ctx.url_flags, &[("rm", Some(readmode_str(toggle_mode)))]),
            )),
            view_all_base: Some(view_all_base),
            archive: true,
            forum_current: false,
            actions: Vec::new(),
            sort_links: Vec::new(),
            mark_all_read: None,
            read_toggle: None,
        },
    );

    let thread_feeds = if tree.message.deleted {
        None
    } else {
        Some(ThreadFeeds {
            atom_url: domain_paths::thread_atom_url(&ctx.config, forum, &thread),
            rss_url: domain_paths::thread_rss_url(&ctx.config, forum, &thread),
        })
    };

    let response = ShowTpl {
        ctx: ctx.clone(),
        thread_id: thread.thread_id,
        canonical: forum
            .and_then(|forum| domain_paths::blog_article_url(&ctx.config, forum, &thread))
            .unwrap_or_else(|| {
                canonical_url(&domain_paths::message_url(&ctx.config, forum, &thread, shown.message_id))
            }),
        title: format!(
            "{} von {}, {}",
            message.subject,
            message.author,
            helpers::posting_date_post(&ctx, &message.created_at)
        ),
        heading_author: &shown.author,
        heading_title: &shown.subject,
        archived: thread.archived,
        thread_view: mode == StandardView::ThreadView,
        fold,
        mark_read_url: if mark_via_js && !thread.archived {
            Some(paths::thread_action_url(&ctx.config, &ctx.url_flags, forum, &thread, "mark-read"))
        } else {
            None
        },
        posting,
        answers,
        tree: tree_view,
        skip_links,
        subnav,
        thread_feeds,
    }
    .into_response();

    Ok(page_cache::cacheable(&ctx, response, page_cache::thread_policy(thread.archived)))
}

fn canonical_url(url: &str) -> String {
    url.split_once('#').map_or(url, |(base, _)| base).to_owned()
}

#[debug_handler]
pub async fn show_thread(
    State(state): State<AppState>,
    ctx: Ctx,
    ThreadSlug(slug): ThreadSlug,
) -> Result<Response, WebError> {
    if let Some(slug) = slug.strip_suffix(".rss") {
        return url_rewrite::thread_feed(&state, &ctx, slug, domain_paths::thread_rss_url).await;
    }

    if let Some(slug) = slug.strip_suffix(".atom") {
        return url_rewrite::thread_feed(&state, &ctx, slug, domain_paths::thread_atom_url).await;
    }

    let thread = base_query(&ctx)
        .slug(slug)
        .hide_invisible(false)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    Ok(helpers::redirect_to_message(&ctx, &thread, thread.message_id, StatusCode::FOUND))
}

#[debug_handler(state = AppState)]
pub async fn open(action: PersonalThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    let open_state = auto_open_state(&action.ctx, &action.thread);
    threads::open_thread(action.thread.thread_id, action.user_id, open_state, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich wieder geöffnet.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn close(action: PersonalThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    let open_state = auto_open_state(&action.ctx, &action.thread);
    threads::close_thread(action.thread.thread_id, action.user_id, open_state, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich geschlossen.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn hide(action: PersonalThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    threads::hide_thread(action.thread.thread_id, action.user_id, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich ausgeblendet.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unhide(action: PersonalThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    threads::unhide_thread(action.thread.thread_id, action.user_id, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich wieder eingeblendet.", params.return_to.as_deref())
        .await
}

#[derive(Debug, Deserialize)]
pub struct MarkReadParams {
    #[serde(default)]
    return_to: Option<String>,
    #[serde(default)]
    message_ids: Vec<i64>,
}

#[debug_handler(state = AppState)]
pub async fn mark_read(
    State(state): State<AppState>,
    action: PersonalThreadAction,
    Form(params): Form<MarkReadParams>,
) -> Result<Response, WebError> {
    if !params.message_ids.is_empty() {
        let seen: Vec<i64> = params
            .message_ids
            .iter()
            .copied()
            .filter(|id| action.thread.messages.iter().any(|m| m.message_id == *id))
            .collect();

        if !seen.is_empty() {
            mark_shown_read(&state, &action.ctx, action.user_id, &action.thread, &seen).await?;
        }

        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    let message_ids: Vec<i64> = action.thread.messages.iter().map(|m| m.message_id).collect();
    mark_shown_read(&state, &action.ctx, action.user_id, &action.thread, &message_ids).await?;

    action
        .redirect("Der Thread wurde erfolgreich als gelesen markiert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn sticky(
    State(state): State<AppState>,
    action: ModerateThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    moderation::stick(&action.forum, &action.thread, action.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    action
        .redirect("Der Thread wurde angepinnt.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unsticky(
    State(state): State<AppState>,
    action: ModerateThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    moderation::unstick(&action.forum, &action.thread, action.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    action
        .redirect("Der Thread ist nicht mehr angepinnt.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn no_archive(
    State(state): State<AppState>,
    action: ModerateThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    moderation::forbid_archive(&action.forum, &action.thread, action.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    action
        .redirect("Der Thread wird beim Archivieren gelöscht.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn do_archive(
    State(state): State<AppState>,
    action: ModerateThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let mut conn = state.pool.acquire().await?;
    moderation::allow_archive(&action.forum, &action.thread, action.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    action
        .redirect("Der Thread wird archiviert.", params.return_to.as_deref())
        .await
}

#[derive(Debug, Default, Deserialize)]
pub struct MoveForm {
    #[serde(
        default,
        deserialize_with = "cf_core::serde_tools::option_string_number::deserialize"
    )]
    forum_id: Option<i64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "threads/move.html.j2")]
pub struct MoveTpl {
    ctx: Ctx,
    title: String,
    action_url: String,
    cancel_url: String,
    forums: Vec<Arc<Forum>>,
    input: MoveForm,
    errors: FieldErrors,
}

impl MoveTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn forum_selected(&self, forum_id: &i64) -> bool {
        self.input.forum_id == Some(*forum_id)
    }
}

#[debug_handler(state = AppState)]
pub async fn move_form(action: ModerateThreadAction) -> Result<Response, WebError> {
    Ok(move_page(&action, MoveForm::default(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn move_thread(
    State(state): State<AppState>,
    action: ModerateThreadAction,
    Form(form): Form<MoveForm>,
) -> Result<Response, WebError> {
    let target = move_targets(&action)
        .into_iter()
        .find(|forum| Some(forum.forum_id) == form.forum_id);

    let Some(to) = target else {
        let mut errors = FieldErrors::new();
        errors.add("forum_id", "Bitte ein Forum wählen.");

        return Ok((StatusCode::UNPROCESSABLE_ENTITY, move_page(&action, form, errors)).into_response());
    };

    let mut conn = state.pool.acquire().await?;

    moderation::move_thread(&action.thread, &action.forum, &to, action.user_id, &mut conn)
        .await?
        .apply(&state)
        .await;

    action.session.insert("flash", "Der Thread wurde verschoben.").await?;

    let url = paths::message_url(&action.ctx, Some(&to), &action.thread, action.thread.message_id);

    Ok(Redirect::to(&url).into_response())
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "threads/new.html.j2")]
pub struct NewTpl {
    ctx: Ctx,
    title: &'static str,
    posting: PostingFormFields,
    forums: Vec<ForumChoice>,
    cancel_url: String,
}

#[derive(Debug)]
pub struct ForumChoice {
    pub forum: Arc<Forum>,
    pub limits: PostingLimits,
}

impl NewTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.posting.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }

    fn forum_selected(&self, forum_id: &i64) -> bool {
        self.posting.form_data.forum_id == Some(*forum_id)
    }

    fn loosest_limits(&self) -> Option<PostingLimits> {
        let limits = self.forums.iter().map(|choice| choice.limits).collect::<Vec<_>>();
        PostingLimits::loosest(&limits)
    }
}

#[debug_handler]
pub async fn new(ctx: Ctx, cookies: Cookies, Form(params): Form<NewThreadParams>) -> Result<Response, WebError> {
    check_create_access(&ctx)?;

    spam::NEW_THREAD.start_at(&cookies, &ctx.config, &paths::new_thread_url(&ctx));
    let form_data = MessageInput {
        subject: params.subject.trim().to_owned(),
        problematic_site: params.problematic_site.trim().to_owned(),
        tags: normalize_tags(&params.tags),
        ..MessageInput::from_env(&ctx, &cookies)
    };

    Ok((robots::NOINDEX, new_thread_form(ctx.clone(), form_data, FieldErrors::new(), Vec::new(), None)).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    Form(data): Form<MessageInput>,
) -> Result<Response, WebError> {
    check_create_access(&ctx)?;

    let forum_url = paths::forum_url(&ctx, ctx.current_forum.as_deref());

    match spam::NEW_THREAD.verify(&cookies, &ctx.config, &data.website, ip) {
        FormCheck::Valid => {}

        FormCheck::Expired => {
            spam::NEW_THREAD.start_at(&cookies, &ctx.config, &paths::new_thread_url(&ctx));

            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                new_thread_form(ctx.clone(), data, spam::expired_errors(), Vec::new(), None),
            )
                .into_response());
        }

        FormCheck::Rejected(_) => return Ok(Redirect::to(&forum_url).into_response()),
    }

    let Some(forum) = target_forum(&ctx, data.forum_id) else {
        let mut errors = FieldErrors::new();
        errors.add("forum_id", "Bitte wählen Sie ein Forum aus.");

        return Ok((StatusCode::UNPROCESSABLE_ENTITY, new_thread_form(ctx.clone(), data, errors, Vec::new(), None))
            .into_response());
    };

    let settings = ctx.settings_for(&forum);
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let uuid = identity::anonymous_uuid(&ctx);
    let input = data.to_new_message(&ctx, uuid.clone());

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors = create::validate(&input, &tags, &settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, new_thread_form(ctx, data, errors, tags.unknown.clone(), None))
            .into_response());
    }

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(&ctx, &input.content, &mentions);
        return Ok(new_thread_form(ctx, data, errors, Vec::new(), Some(preview)).into_response());
    }

    if let Err(retry_after) = hit_post_limit(&state, &ctx, ip).await {
        tracing::info!(%ip, "thread creation limit exceeded");
        return Err(WebError::TooManyRequests(retry_after));
    }

    let opts = CreateOptions {
        create_tags,
        autosubscribe: settings.autosubscribe_on_post.unwrap_or_default(),
        settings: &settings,
    };

    let mut conn = state.pool.acquire().await?;

    let (thread, effects) = match create_thread(&forum, &input, &tags, &mentions, opts, &mut conn).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let form = new_thread_form(ctx, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    effects.apply(&state).await;

    if data.save_identity
        && let Some(uuid) = &uuid
    {
        identity::save(&cookies, &ctx.config, uuid, &data);
    }

    session.insert("flash", "Thread erfolgreich erstellt.").await?;

    Ok(Redirect::to(&paths::message_url(&ctx, helpers::thread_forum(&ctx, &thread), &thread, thread.message_id))
        .into_response())
}
