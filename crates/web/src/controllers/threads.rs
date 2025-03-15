use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::Form as HtmlForm;
use cf_core::validations::FieldErrors;
use cf_domains::forums::Forum;
use cf_domains::notifications::ObjectType;
use cf_domains::page_cache::CachePolicy;
use cf_domains::policies::{CreateTag, CreateThread, Policy};
use cf_domains::rate_limit::ip_key;
use cf_domains::search::IndexMessageJob;
use cf_domains::settings::{Autosubscribe, OpenClose, Options, SortOrder, SortThreads, StandardView};
use cf_domains::threads::create::{self, CreateOptions};
use cf_domains::threads::{Thread, tree};
use cf_domains::{AppState, accounts, messages, notifications, paths as domain_paths, tags, threads};
use cf_jobs::EnqueueOpts;
use serde::Deserialize;
use tower_cookies::Cookies;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink, writable_forums};
use crate::jobs::messages::NotifyNewThreadJob;
use crate::message_input::MessageInput;
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::client_ip::ClientIp;
use crate::middlewares::context::{Ctx, user_settings};
use crate::middlewares::thread_slug::{MessageId, ThreadSlug};
use crate::return_url::{ReturnTo, return_url};
use crate::spam::{self, FormCheck};
use crate::thread_queries::{base_query, list_forum_ids};
use crate::url_flags::UrlFlags;
use crate::view_options::{ViewOptions, readmode_str};
use crate::views::message::{NestedList, Posting, PostingBuilder, preview_html};
use crate::views::subnav::{self, PageNav, Subnav};
use crate::views::threads::{ThreadListBuilder, ThreadView, TreeOptions, list_title, order_links, read_toggle};
use crate::{identity, page_cache, paths};

const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const ARCHIVED_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const DEFAULT_MAX_TAGS: i64 = 3;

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

fn auto_open_state(ctx: &Ctx, thread: &Thread) -> OpenClose {
    let settings = &ctx.settings;
    let all_read = thread
        .tree(settings.sort_messages.unwrap_or(SortOrder::Ascending))
        .is_some_and(|t| t.all_read());

    let open =
        tree::is_open(None, settings.open_close_default, settings.open_close_close_when_read == Some(true), all_read);

    if open { OpenClose::Open } else { OpenClose::Closed }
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

    let thread_page = base_query(&ctx)
        .forums(list_forum_ids(&ctx))
        .include_archived(false)
        .hide_read(user_id.is_some() && (params.unread || (hide_read_setting && !ctx.url_flags.show_read)))
        .unanswered(unanswered)
        .order(order.unwrap_or(SortThreads::NewestFirst))
        .with_tags(true)
        .fetch_page(page, per_page, &state.pool)
        .await?;

    let Some(thread_page) = thread_page else {
        return Err(WebError::NotFound);
    };

    let page = page.unwrap_or(1);
    let base_url = if unanswered {
        domain_paths::unanswered_url(&ctx.config, ctx.current_forum.as_deref())
    } else {
        domain_paths::forum_url(&ctx.config, ctx.current_forum.as_deref())
    };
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
            ..PageNav::default()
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
        subnav,
    }
    .into_response();

    let policy = CachePolicy {
        ttl: Some(CACHE_TTL),
        max_age: None,
    };

    Ok(page_cache::cacheable(&ctx, response, policy))
}

#[derive(Template, WebTemplate)]
#[template(path = "messages/show.html.j2")]
struct ShowTpl<'a> {
    ctx: Ctx,
    title: String,
    heading_author: &'a str,
    heading_title: &'a str,
    archived: bool,
    thread_view: bool,
    posting: Posting<'a>,
    answers: Option<NestedList<'a>>,
    tree: ThreadView<'a>,
    skip_links: Vec<NavLink>,
    subnav: Subnav,
}

const READ_NOTIFICATION_TYPES: [ObjectType; 3] = [
    ObjectType::MessageAnswer,
    ObjectType::MessageCreate,
    ObjectType::MessageMention,
];

#[debug_handler]
pub async fn show(
    State(state): State<AppState>,
    ctx: Ctx,
    vopts: ViewOptions,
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

    if let Some(user) = ctx.current_user.as_ref()
        && !thread.archived
    {
        messages::mark_messages_read(&shown_ids, user.user_id, &state.pool).await?;

        if ctx.settings.delete_read_notifications == Some(true) {
            notifications::delete_for_objects(user.user_id, &shown_ids, &READ_NOTIFICATION_TYPES, &state.pool).await?;
        }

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

    let posting_builder = PostingBuilder::new(&ctx, &thread, tree.message, mid, &return_to);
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
            ..PageNav::default()
        },
    );

    let response = ShowTpl {
        ctx: ctx.clone(),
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

#[debug_handler]
pub async fn open(
    CurrentUser(current_user): CurrentUser,
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    ctx: Ctx,
    ThreadSlug(slug): ThreadSlug,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let thread = base_query(&ctx)
        .slug(slug)
        .hide_invisible(false)
        .with_messages(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    threads::open_thread(thread.thread_id, current_user.user_id, auto_open_state(&ctx, &thread), &state.pool).await?;

    session
        .insert("flash", "Der Thread wurde erfolgreich wieder geöffnet.")
        .await?;

    let anchor = format!("t{}", thread.thread_id);
    let fallback = paths::forum_url(&ctx, ctx.current_forum.as_deref());
    let url = return_url(&ctx.config, &headers, params.return_to.as_deref(), &fallback, Some(&anchor));

    Ok(Redirect::to(&url).into_response())
}

#[debug_handler]
pub async fn close(
    CurrentUser(current_user): CurrentUser,
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    ctx: Ctx,
    ThreadSlug(slug): ThreadSlug,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let thread = base_query(&ctx)
        .slug(slug)
        .hide_invisible(false)
        .with_messages(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    threads::close_thread(thread.thread_id, current_user.user_id, auto_open_state(&ctx, &thread), &state.pool).await?;

    session
        .insert("flash", "Der Thread wurde erfolgreich geschlossen.")
        .await?;

    let anchor = format!("t{}", thread.thread_id);
    let fallback = paths::forum_url(&ctx, ctx.current_forum.as_deref());
    let url = return_url(&ctx.config, &headers, params.return_to.as_deref(), &fallback, Some(&anchor));

    Ok(Redirect::to(&url).into_response())
}

#[debug_handler]
pub async fn hide(
    CurrentUser(current_user): CurrentUser,
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    ctx: Ctx,
    ThreadSlug(slug): ThreadSlug,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let thread = base_query(&ctx)
        .slug(slug)
        .hide_invisible(false)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    threads::hide_thread(thread.thread_id, current_user.user_id, &state.pool).await?;

    session
        .insert("flash", "Der Thread wurde erfolgreich ausgeblendet.")
        .await?;

    let anchor = format!("t{}", thread.thread_id);
    let fallback = paths::forum_url(&ctx, ctx.current_forum.as_deref());
    let url = return_url(&ctx.config, &headers, params.return_to.as_deref(), &fallback, Some(&anchor));

    Ok(Redirect::to(&url).into_response())
}

#[debug_handler]
pub async fn unhide(
    CurrentUser(current_user): CurrentUser,
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    ctx: Ctx,
    ThreadSlug(slug): ThreadSlug,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let thread = base_query(&ctx)
        .slug(slug)
        .hide_invisible(false)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    threads::unhide_thread(thread.thread_id, current_user.user_id, &state.pool).await?;

    session
        .insert("flash", "Der Thread wurde erfolgreich wieder eingeblendet.")
        .await?;

    let anchor = format!("t{}", thread.thread_id);
    let fallback = paths::forum_url(&ctx, ctx.current_forum.as_deref());
    let url = return_url(&ctx.config, &headers, params.return_to.as_deref(), &fallback, Some(&anchor));

    Ok(Redirect::to(&url).into_response())
}

#[debug_handler]
pub async fn mark_read(
    CurrentUser(current_user): CurrentUser,
    State(state): State<AppState>,
    session: Session,
    headers: HeaderMap,
    ctx: Ctx,
    ThreadSlug(slug): ThreadSlug,
    Form(params): Form<ReturnTo>,
) -> Result<Response, WebError> {
    let thread = base_query(&ctx)
        .slug(slug)
        .hide_invisible(false)
        .with_messages(true)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(WebError::NotFound)?;

    threads::mark_thread_read(&thread, current_user.user_id, &state.pool).await?;

    session
        .insert("flash", "Der Thread wurde erfolgreich als gelesen markiert.")
        .await?;

    let anchor = format!("t{}", thread.thread_id);
    let fallback = paths::forum_url(&ctx, ctx.current_forum.as_deref());
    let url = return_url(&ctx.config, &headers, params.return_to.as_deref(), &fallback, Some(&anchor));

    Ok(Redirect::to(&url).into_response())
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
    unknown_tags: Vec<String>,
    preview: Option<String>,
    show_author: bool,
    max_length: i64,
    anonymous: bool,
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
    let input = data.to_new_thread(&ctx, uuid.clone());

    let tags = tags::resolve(&input.tags, &state.pool).await?;
    let errors = create::validate(&input, &tags, &settings, create_tags, &state.pool).await?;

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
        return Ok(WebError::TooManyRequests(retry_after).response(ctx));
    }

    let opts = CreateOptions {
        create_tags,
        autosubscribe: ctx.current_user.is_some() && settings.autosubscribe_on_post != Some(Autosubscribe::No),
    };

    let mut tx = state.pool.begin().await?;

    let (thread, message_id) = create::create_thread(forum.forum_id, &input, &tags, &mentions, opts, &mut tx).await?;
    cf_jobs::enqueue(NotifyNewThreadJob { message_id }, EnqueueOpts::default(), &mut tx).await?;
    cf_jobs::enqueue(IndexMessageJob { message_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    state.page_cache.invalidate_all().await;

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
        show_author: ctx.current_user.is_none(),
        anonymous: ctx.current_user.is_none(),
        max_length: settings.max_message_length.unwrap_or_default(),
        form_data,
        forums,
        errors,
        unknown_tags,
        preview,
        ctx,
    }
}

async fn hit_post_limit(state: &AppState, ctx: &Ctx, ip: IpAddr) -> Result<(), Duration> {
    match ctx.current_user.as_deref() {
        Some(user) if user.admin || user.moderator => Ok(()),
        Some(user) => state.limits.post_user.hit(&user.user_id.to_string()).await,
        None => state.limits.post_ip.hit(&ip_key(ip)).await,
    }
}

fn check_create_access(ctx: &Ctx) -> Result<(), WebError> {
    match ctx.current_forum.as_deref() {
        Some(forum) => Ok(CreateThread::new(ctx.actor(), forum).check()?),
        None if writable_forums(ctx).is_empty() => Err(WebError::Forbidden),
        None => Ok(()),
    }
}

fn target_forum(ctx: &Ctx, forum_id: Option<i64>) -> Option<Arc<Forum>> {
    match &ctx.current_forum {
        Some(forum) => Some(forum.clone()),
        None => writable_forums(ctx)
            .into_iter()
            .find(|forum| Some(forum.forum_id) == forum_id),
    }
}
