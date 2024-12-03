use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use cf_domains::settings::SortThreads;
use cf_domains::threads::ThreadQuery;
use cf_domains::visibility::Deleted;
use cf_domains::{AppState, paths as domain_paths, threads};
use serde::Deserialize;

use crate::error::WebError;
use crate::helpers::{self, PageLink};
use crate::middlewares::context::Ctx;
use crate::view_options::{ViewOptions, order_str};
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
    order_links: Vec<NavLink>,
    read_toggle: Option<NavLink>,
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
    let forum_ids = if let Some(forum) = ctx.current_forum.as_ref() {
        vec![forum.forum_id]
    } else {
        ctx.visible_forums
            .iter()
            .filter(|f| f.visible)
            .map(|f| f.forum_id)
            .collect()
    };

    ThreadQuery::new()
        .forums(forum_ids)
        .user_id(ctx.current_user.as_ref().map(|u| u.user_id))
        .view_all(ctx.view_all())
        .deleted(Deleted::ShowWithReason)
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
        domain_paths::unanswered_url(&ctx.config, ctx.current_forum.as_ref())
    } else {
        domain_paths::forum_url(&ctx.config, ctx.current_forum.as_ref())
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
        .map(|(order, label)| NavLink {
            label,
            url: helpers::page_url(&base_url, flags, &[("order", Some(order_str(order)))], page),
        })
        .collect()
    } else {
        vec![]
    };

    let read_toggle = (user_id.is_some() && hide_read_setting && !params.unread && !ctx.view_all()).then(|| {
        if flags.show_read {
            NavLink {
                label: "gelesene Threads ausblenden",
                url: paths::with_params(&base_url, flags, &[("srt", None)]),
            }
        } else {
            NavLink {
                label: "gelesene Threads anzeigen",
                url: paths::with_params(&base_url, flags, &[("srt", Some("yes"))]),
            }
        }
    });

    let title = match (unanswered, params.unread, ctx.current_forum.as_ref().map(|f| f.name.as_str())) {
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
        order_links,
        read_toggle,
    }
    .into_response();

    Ok(page_cache::cacheable(&ctx, response, Some(CACHE_TTL)))
}
