use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::Form as HtmlForm;
use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use cf_domains::badges::NewMessageBadgeDistributorJob;
use cf_domains::forums::Forum;
use cf_domains::live::LiveEvent;
use cf_domains::messages::create::{self, CreateOptions};
use cf_domains::notifications::ObjectType;
use cf_domains::page_cache::{CachePolicy, invalidate_thread};
use cf_domains::policies::{CreateTag, Policy};
use cf_domains::search::IndexMessageJob;
use cf_domains::settings::{Options, SortOrder, SortThreads, StandardView};
use cf_domains::threads::create::create_thread;
use cf_domains::threads::{ThreadQuery, moderation};
use cf_domains::{AppState, accounts, media, messages, notifications, paths as domain_paths, tags, threads};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, DEFAULT_MAX_TAGS, PageLink, hit_post_limit, writable_forums};
use crate::jobs::messages::{IndexMessageImagesJob, NotifyNewThreadJob, NotifyThreadMovedJob};
use crate::message_input::MessageInput;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::{Ctx, user_settings};
use crate::middlewares::thread_slug::{MessageId, ThreadSlug};
use crate::return_url::ReturnTo;
use crate::spam::{self, FormCheck};
use crate::thread_queries::{base_query, list_forum_ids};
use crate::url_flags::UrlFlags;
use crate::view_options::{ViewOptions, order_str, readmode_str};
use crate::views::message::{NestedList, Posting, PostingBuilder, preview_html};
use crate::views::subnav::{self, PageNav, Subnav};
use crate::views::threads::{ThreadListBuilder, ThreadView, TreeOptions, list_title, order_links, read_toggle};
use crate::{identity, page_cache, paths};

mod utils;

use utils::{ThreadAction, auto_open_state, check_create_access, target_forum};

const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const ARCHIVED_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Deserialize)]
pub struct Params {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub unread: bool,
}

struct NavLink {
    label: &'static str,
    url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "threads/index.html.j2")]
struct ListTpl<'a> {
    ctx: Ctx,
    title: String,
    threads: Vec<ThreadView<'a>>,
    page_links: Vec<PageLink>,
    show_archive_hint: bool,
    refresh: Option<i64>,
    subnav: Subnav,
    live: LiveList,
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
    let base_url = list_base_url(&ctx, unanswered);
    let flags = &ctx.url_flags;

    let unread_param = if params.unread { Some("yes") } else { None };
    let current_url = helpers::page_url(&base_url, flags, &[("unread", unread_param)], page);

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
            view_all_base: Some(helpers::page_url(&base_url, &UrlFlags::default(), &[("unread", unread_param)], page)),
            archive: true,
            mark_all_read: if user_id.is_some() && !thread_page.threads.is_empty() {
                Some(page)
            } else {
                None
            },
            read_toggle: read_toggle(user_id, hide_read_setting, &base_url, flags, &ctx, &params),
            readmode_toggle: None,
            actions: Vec::new(),
            thread: None,
        },
    );

    let response = ListTpl {
        ctx: ctx.clone(),
        title: list_title(&ctx, &params, unanswered),
        threads: thread_views,
        page_links: if use_paging {
            helpers::pagination(
                page,
                thread_page.pages,
                &base_url,
                flags,
                &[("unread", params.unread.then_some("yes"))],
            )
        } else {
            vec![]
        },
        show_archive_hint: !use_paging || page >= thread_page.pages,
        refresh: ctx.settings.autorefresh.filter(|minutes| *minutes > 0),
        live: live_list(&ctx, &vopts, order, params.unread, unanswered, page),
        subnav,
    }
    .into_response();

    let policy = CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age: None,
    };

    Ok(page_cache::cacheable(&ctx, response, policy))
}

fn list_query(ctx: &Ctx, unread: bool, unanswered: bool, order: Option<SortThreads>) -> ThreadQuery {
    let signed_in = ctx.current_user.is_some();
    let hide_read_setting = ctx.settings.hide_read_threads.unwrap_or_default();

    base_query(ctx)
        .forums(list_forum_ids(ctx))
        .include_archived(false)
        .hide_read(signed_in && (unread || (hide_read_setting && !ctx.url_flags.show_read)))
        .unanswered(unanswered)
        .order(order.unwrap_or(SortThreads::NewestFirst))
        .with_tags(true)
}

fn list_base_url(ctx: &Ctx, unanswered: bool) -> String {
    if unanswered {
        domain_paths::unanswered_url(&ctx.config, ctx.current_forum.as_deref())
    } else {
        domain_paths::forum_url(&ctx.config, ctx.current_forum.as_deref())
    }
}

fn live_list(
    ctx: &Ctx,
    vopts: &ViewOptions,
    order: Option<SortThreads>,
    unread: bool,
    unanswered: bool,
    page: i64,
) -> LiveList {
    let topic = match ctx.current_forum.as_deref() {
        Some(forum) => format!("forum:{}", forum.forum_id),
        None => "forum:all".to_owned(),
    };

    let order = order.unwrap_or(SortThreads::NewestFirst);
    let entry_base = domain_paths::thread_entry_url(&ctx.config, ctx.current_forum.as_deref(), ":id");
    let entry = helpers::page_url(
        &entry_base,
        &ctx.url_flags,
        &[
            ("unread", if unread { Some("yes") } else { None }),
            ("unanswered", if unanswered { Some("yes") } else { None }),
            ("order", vopts.order_from_query().map(order_str)),
        ],
        page,
    );

    let insert = if page > 1 {
        "none"
    } else if order == SortThreads::Ascending {
        "bottom"
    } else {
        "top"
    };

    LiveList {
        topic,
        entry,
        insert,
        move_up: order == SortThreads::NewestFirst,
    }
}

#[derive(Debug, Deserialize)]
pub struct EntryParams {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub unread: bool,
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub unanswered: bool,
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
}

const READ_NOTIFICATION_TYPES: [ObjectType; 4] = [
    ObjectType::MessageAnswer,
    ObjectType::MessageCreate,
    ObjectType::MessageMention,
    ObjectType::ThreadMoved,
];

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
    headers: HeaderMap,
    ThreadSlug(slug): ThreadSlug,
    MessageId(mid): MessageId,
) -> Result<Response, WebError> {
    let mut thread = base_query(&ctx)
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

    let read_before: Option<HashSet<i64>> = fold.then(|| {
        thread
            .messages
            .iter()
            .filter(|m| m.is_read)
            .map(|m| m.message_id)
            .collect()
    });

    if let Some(user) = ctx.current_user.as_ref()
        && !thread.archived
        && !mark_via_js
        && !helpers::is_js_fetch(&headers)
    {
        mark_shown_read(&state, &ctx, user.user_id, &shown_ids).await?;

        for message in thread.messages.iter_mut() {
            if shown_ids.contains(&message.message_id) {
                message.is_read = true;
            }
        }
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
    let view_all_base = if ctx.view_all() && message.deleted {
        domain_paths::forum_url(&ctx.config, forum)
    } else {
        message_url.clone()
    };

    let subnav = Subnav::build(
        &ctx,
        PageNav {
            readmode_toggle: Some(subnav::NavLink::new(
                toggle_label,
                paths::with_params(&message_url, &ctx.url_flags, &[("rm", Some(readmode_str(toggle_mode)))]),
            )),
            thread: Some(&thread),
            view_all_base: Some(view_all_base),
            archive: true,
            forum_current: false,
            actions: Vec::new(),
            sort_links: Vec::new(),
            mark_all_read: None,
            read_toggle: None,
        },
    );

    let response = ShowTpl {
        ctx: ctx.clone(),
        thread_id: thread.thread_id,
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
        mark_read_url: (mark_via_js && !thread.archived)
            .then(|| paths::thread_action_url(&ctx.config, &ctx.url_flags, forum, &thread, "mark-read")),
        posting,
        answers,
        tree: tree_view,
        skip_links,
        subnav,
    }
    .into_response();

    let max_age = if thread.archived { Some(ARCHIVED_MAX_AGE) } else { None };

    let policy = CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age,
    };

    Ok(page_cache::cacheable(&ctx, response, policy))
}

#[debug_handler]
pub async fn show_thread(
    State(state): State<AppState>,
    ctx: Ctx,
    ThreadSlug(slug): ThreadSlug,
) -> Result<Response, WebError> {
    let thread = base_query(&ctx)
        .slug(slug)
        .hide_invisible(false)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    Ok(helpers::redirect_to_message(&ctx, &thread, thread.message_id, StatusCode::FOUND))
}

#[debug_handler(state = AppState)]
pub async fn open(action: ThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    let open_state = auto_open_state(&action.ctx, &action.thread);
    threads::open_thread(action.thread.thread_id, action.user_id, open_state, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich wieder geöffnet.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn close(action: ThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    let open_state = auto_open_state(&action.ctx, &action.thread);
    threads::close_thread(action.thread.thread_id, action.user_id, open_state, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich geschlossen.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn hide(action: ThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    threads::hide_thread(action.thread.thread_id, action.user_id, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich ausgeblendet.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unhide(action: ThreadAction, Form(params): Form<ReturnTo>) -> Result<Response, WebError> {
    threads::unhide_thread(action.thread.thread_id, action.user_id, &action.pool).await?;

    action
        .redirect("Der Thread wurde erfolgreich wieder eingeblendet.", params.return_to.as_deref())
        .await
}

async fn mark_shown_read(state: &AppState, ctx: &Ctx, user_id: i64, message_ids: &[i64]) -> Result<(), WebError> {
    messages::mark_messages_read(message_ids, user_id, &state.pool).await?;

    if ctx.settings.delete_read_notifications == Some(true) {
        notifications::delete_for_objects(user_id, message_ids, &READ_NOTIFICATION_TYPES, &state.pool).await?;
    }

    state.live.publish(LiveEvent::CountsChanged { user_id });

    Ok(())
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
    action: ThreadAction,
    HtmlForm(params): HtmlForm<MarkReadParams>,
) -> Result<Response, WebError> {
    if !params.message_ids.is_empty() {
        let seen: Vec<i64> = params
            .message_ids
            .iter()
            .copied()
            .filter(|id| action.thread.messages.iter().any(|m| m.message_id == *id))
            .collect();

        if !action.thread.archived && !seen.is_empty() {
            mark_shown_read(&state, &action.ctx, action.user_id, &seen).await?;
        }

        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    threads::mark_thread_read(&action.thread, action.user_id, &action.pool).await?;
    state.live.publish(LiveEvent::CountsChanged {
        user_id: action.user_id,
    });

    action
        .redirect("Der Thread wurde erfolgreich als gelesen markiert.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn sticky(
    State(state): State<AppState>,
    action: ThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let forum = action.moderated_forum()?;
    let mut conn = state.pool.acquire().await?;
    moderation::stick(&action.thread, action.user_id, &mut conn).await?;

    invalidate_thread(&state, forum, &action.thread, &[]).await?;
    state.live.publish(LiveEvent::thread_changed(forum, &action.thread));
    action
        .redirect("Der Thread wurde angepinnt.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn unsticky(
    State(state): State<AppState>,
    action: ThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let forum = action.moderated_forum()?;
    let mut conn = state.pool.acquire().await?;
    moderation::unstick(&action.thread, action.user_id, &mut conn).await?;

    invalidate_thread(&state, forum, &action.thread, &[]).await?;
    state.live.publish(LiveEvent::thread_changed(forum, &action.thread));
    action
        .redirect("Der Thread ist nicht mehr angepinnt.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn no_archive(
    State(state): State<AppState>,
    action: ThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let forum = action.moderated_forum()?;
    let mut conn = state.pool.acquire().await?;
    moderation::forbid_archive(&action.thread, action.user_id, &mut conn).await?;

    invalidate_thread(&state, forum, &action.thread, &[]).await?;
    state.live.publish(LiveEvent::thread_changed(forum, &action.thread));
    action
        .redirect("Der Thread wird beim Archivieren gelöscht.", params.return_to.as_deref())
        .await
}

#[debug_handler(state = AppState)]
pub async fn do_archive(
    State(state): State<AppState>,
    action: ThreadAction,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let forum = action.moderated_forum()?;
    let mut conn = state.pool.acquire().await?;
    moderation::allow_archive(&action.thread, action.user_id, &mut conn).await?;

    invalidate_thread(&state, forum, &action.thread, &[]).await?;
    state.live.publish(LiveEvent::thread_changed(forum, &action.thread));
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

fn move_targets(action: &ThreadAction) -> Vec<Arc<Forum>> {
    action
        .ctx
        .visible_forums
        .iter()
        .filter(|forum| forum.forum_id != action.thread.forum_id)
        .cloned()
        .collect()
}

fn move_page(action: &ThreadAction, forum: &Forum, input: MoveForm, errors: FieldErrors) -> MoveTpl {
    let subject = action.thread.root().map(|m| m.subject.as_str()).unwrap_or_default();

    MoveTpl {
        title: format!("Thread „{subject}“ verschieben"),
        action_url: paths::thread_action_url(
            &action.ctx.config,
            &action.ctx.url_flags,
            Some(forum),
            &action.thread,
            "move",
        ),
        cancel_url: paths::message_url(&action.ctx, Some(forum), &action.thread, action.thread.message_id),
        forums: move_targets(action),
        ctx: action.ctx.clone(),
        input,
        errors,
    }
}

#[debug_handler(state = AppState)]
pub async fn move_form(action: ThreadAction) -> Result<Response, WebError> {
    let forum = action.moderated_forum()?;

    Ok(move_page(&action, forum, MoveForm::default(), FieldErrors::new()).into_response())
}

#[debug_handler(state = AppState)]
pub async fn move_thread(
    State(state): State<AppState>,
    action: ThreadAction,
    HtmlForm(form): HtmlForm<MoveForm>,
) -> Result<Response, WebError> {
    let from = action.moderated_forum()?;
    let target = move_targets(&action)
        .into_iter()
        .find(|forum| Some(forum.forum_id) == form.forum_id);

    let Some(to) = target else {
        let mut errors = FieldErrors::new();
        errors.add("forum_id", "Bitte ein Forum wählen.");

        return Ok((StatusCode::UNPROCESSABLE_ENTITY, move_page(&action, from, form, errors)).into_response());
    };

    let mut tx = state.pool.begin().await?;
    moderation::move_thread(&action.thread, from, &to, action.user_id, &mut tx).await?;

    let notify = NotifyThreadMovedJob {
        message_id: action.thread.message_id,
        from_forum_id: from.forum_id,
        actor_id: action.user_id,
    };
    cf_jobs::enqueue(notify, EnqueueOpts::default(), &mut tx).await?;
    tx.commit().await?;

    invalidate_thread(&state, from, &action.thread, &[]).await?;
    state.live.publish(LiveEvent::thread_changed(from, &action.thread));
    invalidate_thread(&state, &to, &action.thread, &[]).await?;
    state.live.publish(LiveEvent::thread_changed(&to, &action.thread));
    action.session.insert("flash", "Der Thread wurde verschoben.").await?;

    let url = paths::message_url(&action.ctx, Some(&to), &action.thread, action.thread.message_id);

    Ok(helpers::redirect(StatusCode::SEE_OTHER, &url))
}

#[derive(Debug, Template, WebTemplate)]
#[template(path = "threads/new.html.j2")]
pub struct NewTpl {
    ctx: Ctx,
    title: &'static str,
    form_data: MessageInput,
    forums: Vec<Arc<Forum>>,
    errors: FieldErrors,
    tag_inputs: Vec<(usize, String)>,
    min_tags: i64,
    unknown_tags: Vec<String>,
    preview: Option<String>,
    show_author: bool,
    min_length: i64,
    max_length: i64,
    upload_max: i64,
    anonymous: bool,
    cancel_url: String,
}

impl NewTpl {
    fn error_list(&self, name: &str) -> Vec<&str> {
        self.errors.get(name)
    }

    fn field_id(&self, name: &str) -> String {
        name.to_owned()
    }

    fn forum_selected(&self, forum_id: &i64) -> bool {
        self.form_data.forum_id == Some(*forum_id)
    }

    fn tag_unknown(&self, value: &str) -> bool {
        self.unknown_tags.contains(&value.trim().to_lowercase())
    }

    fn preview_author(&self) -> &str {
        match self.ctx.current_user.as_deref() {
            Some(user) => &user.username,
            None => &self.form_data.author,
        }
    }
}

#[debug_handler]
pub async fn new(ctx: Ctx, cookies: Cookies) -> Result<Response, WebError> {
    check_create_access(&ctx)?;

    spam::NEW_THREAD.start_at(&cookies, &ctx.config, &paths::new_thread_url(&ctx));
    let form_data = MessageInput::from_env(&ctx, &cookies);

    Ok(new_thread_form(ctx.clone(), &ctx.settings, form_data, FieldErrors::new(), Vec::new(), None).into_response())
}

#[debug_handler]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    session: Session,
    cookies: Cookies,
    ClientIp(ip): ClientIp,
    HtmlForm(data): HtmlForm<MessageInput>,
) -> Result<Response, WebError> {
    check_create_access(&ctx)?;

    let forum_url = paths::forum_url(&ctx, ctx.current_forum.as_deref());

    if !data.website.is_empty() {
        spam::NEW_THREAD.log_rejection("honeypot", ip);
        return Ok(Redirect::to(&forum_url).into_response());
    }

    match spam::NEW_THREAD.check(&cookies, &ctx.config) {
        FormCheck::Valid => {}

        FormCheck::Expired => {
            spam::NEW_THREAD.start_at(&cookies, &ctx.config, &paths::new_thread_url(&ctx));

            let mut errors = FieldErrors::new();
            errors.add("form", spam::EXPIRED_MESSAGE);

            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                new_thread_form(ctx.clone(), &ctx.settings, data, errors, Vec::new(), None),
            )
                .into_response());
        }

        FormCheck::Rejected(reason) => {
            spam::NEW_THREAD.log_rejection(reason, ip);
            return Ok(Redirect::to(&forum_url).into_response());
        }
    }

    let Some(forum) = target_forum(&ctx, data.forum_id) else {
        let mut errors = FieldErrors::new();
        errors.add("forum_id", "Bitte wähle ein Forum aus.");

        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            new_thread_form(ctx.clone(), &ctx.settings, data, errors, Vec::new(), None),
        )
            .into_response());
    };

    let settings = user_settings(&state, ctx.current_user.as_deref(), Some(&forum));
    let create_tags = CreateTag::new(ctx.actor()).allowed();
    let uuid = identity::anonymous_uuid(&ctx);
    let input = data.to_new_message(&ctx, uuid.clone());

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors = create::validate(&input, &tags, &settings, create_tags, &mut *state.pool.acquire().await?).await?;

    if !errors.is_empty() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            new_thread_form(ctx, &settings, data, errors, tags.unknown.clone(), None),
        )
            .into_response());
    }

    let mentions = accounts::resolve_mentions(&input.content, &state.pool).await?;

    if data.preview {
        let preview = preview_html(&ctx, &input.content, &mentions);
        return Ok(new_thread_form(ctx, &settings, data, errors, Vec::new(), Some(preview)).into_response());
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

    let mut tx = state.pool.begin().await?;

    let (thread, message_id) = match create_thread(forum.forum_id, &input, &tags, &mentions, opts, &mut tx).await {
        Ok(created) => created,

        Err(CoreError::Validation(errors)) => {
            let form = new_thread_form(ctx, &settings, data, errors, tags.unknown.clone(), None);
            return Ok((StatusCode::UNPROCESSABLE_ENTITY, form).into_response());
        }

        Err(err) => return Err(err.into()),
    };

    cf_jobs::enqueue(NotifyNewThreadJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageImagesJob { message_id }, EnqueueOpts::default(), &mut tx).await?;

    if ctx.user_id().is_some() {
        cf_jobs::enqueue(NewMessageBadgeDistributorJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    }

    tx.commit().await?;

    invalidate_thread(&state, &forum, &thread, &[]).await?;
    state.live.publish(LiveEvent::MessageCreated {
        forum_id: forum.forum_id,
        thread_id: thread.thread_id,
        message_id,
        new_thread: true,
    });

    if data.save_identity
        && let Some(uuid) = &uuid
    {
        identity::save(&cookies, &ctx.config, uuid, &data);
    }

    session.insert("flash", "Thread erfolgreich erstellt.").await?;

    Ok(helpers::redirect_to_message(&ctx, &thread, message_id, StatusCode::SEE_OTHER))
}

fn new_thread_form(
    ctx: Ctx,
    settings: &Options,
    form_data: MessageInput,
    errors: FieldErrors,
    unknown_tags: Vec<String>,
    preview: Option<String>,
) -> NewTpl {
    let forums = if ctx.current_forum.is_some() {
        Vec::new()
    } else {
        writable_forums(&ctx)
    };

    let max_tags = settings.max_tags_per_message.unwrap_or(DEFAULT_MAX_TAGS).max(0) as usize;

    NewTpl {
        title: "neuen Thread erstellen",
        tag_inputs: form_data.tag_inputs(max_tags),
        min_tags: settings.min_tags_per_message.unwrap_or_default(),
        show_author: ctx.current_user.is_none(),
        anonymous: ctx.current_user.is_none(),
        min_length: settings.min_message_length.unwrap_or_default(),
        max_length: settings.max_message_length.unwrap_or_default(),
        upload_max: media::max_filesize_mb(settings) * 1024 * 1024,
        cancel_url: paths::forum_url(&ctx, ctx.current_forum.as_deref()),
        form_data,
        forums,
        errors,
        unknown_tags,
        preview,
        ctx,
    }
}
