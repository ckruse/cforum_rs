use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Form, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use cf_domains::settings::{OpenClose, SortOrder, SortThreads};
use cf_domains::threads::{Thread, ThreadQuery, tree};
use cf_domains::visibility::Deleted;
use cf_domains::{AppState, paths as domain_paths, threads};
use serde::Deserialize;
use tower_sessions::Session;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::auth::CurrentUser;
use crate::middlewares::context::Ctx;
use crate::middlewares::thread_slug::ThreadSlug;
use crate::return_url::{ReturnTo, return_url};
use crate::url_flags::UrlFlags;
use crate::view_options::{ViewOptions, order_str};
use crate::views::subnav::{self, PageNav, Subnav};
use crate::views::thread_list::{ThreadListBuilder, ThreadView};
use crate::{page_cache, paths};

const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Deserialize)]
pub struct Params {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    unread: bool,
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

fn base_query(ctx: &Ctx) -> ThreadQuery {
    let forum_ids = if let Some(forum) = ctx.current_forum.as_deref() {
        vec![forum.forum_id]
    } else {
        ctx.visible_forums.iter().map(|f| f.forum_id).collect()
    };

    ThreadQuery::new()
        .forums(forum_ids)
        .user_id(ctx.current_user.as_ref().map(|u| u.user_id))
        .view_all(ctx.view_all())
        .deleted(Deleted::ShowWithReason)
}

fn list_forum_ids(ctx: &Ctx) -> Vec<i64> {
    if let Some(forum) = ctx.current_forum.as_deref() {
        vec![forum.forum_id]
    } else {
        ctx.visible_forums
            .iter()
            .filter(|f| f.visible)
            .map(|f| f.forum_id)
            .collect()
    }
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

    let order_links = if user_id.is_none() {
        let current = order.unwrap_or(SortThreads::NewestFirst);

        [
            (SortThreads::Ascending, "aufsteigend sortieren"),
            (SortThreads::Descending, "absteigend sortieren"),
            (SortThreads::NewestFirst, "neueste zuerst"),
        ]
        .into_iter()
        .filter(|(order, _)| *order != current)
        .map(|(order, label)| {
            subnav::NavLink::new(label, helpers::page_url(&base_url, flags, &[("order", Some(order_str(order)))], page))
        })
        .collect()
    } else {
        vec![]
    };

    let read_toggle = if user_id.is_some() && hide_read_setting && !params.unread && !ctx.view_all() {
        if flags.show_read {
            Some(subnav::NavLink::new(
                "gelesene Threads ausblenden",
                paths::with_params(&base_url, flags, &[("srt", None)]),
            ))
        } else {
            Some(subnav::NavLink::new(
                "gelesene Threads anzeigen",
                paths::with_params(&base_url, flags, &[("srt", Some("yes"))]),
            ))
        }
    } else {
        None
    };

    let subnav = Subnav::build(
        &ctx,
        PageNav {
            forum_current: !unanswered && !params.unread,
            sort_links: order_links,
            view_all_base: Some(helpers::page_url(&base_url, &UrlFlags::default(), &[("unread", unread_param)], page)),
            archive: true,
            mark_all_read: if user_id.is_some() && !thread_page.threads.is_empty() {
                Some(page)
            } else {
                None
            },
            read_toggle,
            ..PageNav::default()
        },
    );

    let title = match (unanswered, params.unread, ctx.current_forum.as_deref().map(|f| f.name.as_str())) {
        (true, _, Some(name)) => format!("unbeantwortete Threads – {name}"),
        (true, _, None) => "unbeantwortete Threads".to_owned(),
        (false, true, Some(name)) => format!("ungelesene Threads – {name}"),
        (false, true, None) => "ungelesene Threads".to_owned(),
        (false, false, Some(name)) => name.to_owned(),
        (false, false, None) => "Alle Foren".to_owned(),
    };

    let response = ListTpl {
        ctx: ctx.clone(),
        title,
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

    Ok(page_cache::cacheable(&ctx, response, Some(CACHE_TTL)))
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
