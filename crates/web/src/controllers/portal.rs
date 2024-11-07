use std::collections::HashMap;
use std::time::Duration;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use cf_core::config::Config;
use cf_domains::forums::Forum;
use cf_domains::messages::{self, UnreadCount};
use cf_domains::threads::{self, Thread};
use cf_domains::visibility::{Deleted, Visibility};
use cf_domains::{AppState, paths};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::{helpers, page_cache};

const THREADS_PER_FORUM: i64 = 3;
const UNANSWERED: i64 = 3;
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

struct Section {
    id: String,
    title: String,
    path: String,
    all_suffix: String,
    unread: Option<Unread>,
    threads: Vec<Thread>,
}

struct Unread {
    path: String,
    messages: i64,
}

#[derive(Template, WebTemplate)]
#[template(path = "portal/index.html.j2")]
struct Index<'a> {
    ctx: Ctx,
    title: &'a str,
    unread_total: Option<UnreadCount>,
    sections: Vec<Section>,
}

#[debug_handler]
pub async fn index(State(state): State<AppState>, ctx: Ctx) -> Result<Response, WebError> {
    let forums = ctx.visible_forums.iter().filter(|f| f.visible).collect::<Vec<_>>();
    let forum_ids = forums.iter().map(|f| f.forum_id).collect::<Vec<_>>();
    let user_id = ctx.current_user.as_ref().map(|u| u.user_id);

    let visibility = Visibility {
        forum_ids,
        user_id,
        deleted: Deleted::Hide,
        view_all: ctx.view_all,
    };

    let (mut latest, mut unanswered, unread) = tokio::try_join!(
        threads::latest_per_forum(&visibility, THREADS_PER_FORUM, &state.pool),
        threads::unanswered(&visibility, UNANSWERED, &state.pool),
        messages::count_unread_by_forum(&visibility, &state.pool),
    )?;

    tokio::try_join!(
        threads::load_messages(&mut latest, &visibility, &state.pool),
        threads::load_messages(&mut unanswered, &visibility, &state.pool),
    )?;

    let unread_total = user_id.map(|_| UnreadCount {
        threads: unread.values().map(|u| u.threads).sum(),
        messages: unread.values().map(|u| u.messages).sum(),
    });

    let config = &ctx.config;
    let mut sections = Vec::with_capacity(forums.len() + 2);

    sections.push(Section {
        id: "portal-all".to_owned(),
        title: "alle Foren".to_owned(),
        path: paths::forum_url(config, None),
        all_suffix: " in allen Foren".to_owned(),
        unread: unread_total.filter(|u| u.messages > 0).map(|u| Unread {
            path: paths::forum_unread_url(config, None),
            messages: u.messages,
        }),
        threads: latest.first().cloned().into_iter().collect(),
    });

    let mut by_forum: HashMap<i64, Vec<Thread>> = HashMap::new();
    for thread in latest {
        by_forum.entry(thread.forum_id).or_default().push(thread);
    }

    for forum in &forums {
        sections.push(Section {
            id: format!("portal-forum-{}", forum.forum_id),
            title: forum.name.clone(),
            path: paths::forum_url(config, Some(forum)),
            all_suffix: format!(" in {}", forum.name),
            unread: get_unread(forum, &unread, &ctx.config),
            threads: by_forum.remove(&forum.forum_id).unwrap_or_default(),
        });
    }

    sections.push(Section {
        id: "portal-unanswered".to_owned(),
        title: "Threads ohne Antwort".to_owned(),
        path: paths::unanswered_url(config, None),
        all_suffix: " ohne Antwort".to_owned(),
        unread: None,
        threads: unanswered,
    });

    let response = Index {
        ctx: ctx.clone(),
        title: "Übersicht",
        unread_total,
        sections,
    }
    .into_response();

    Ok(page_cache::cacheable(&ctx, response, Some(CACHE_TTL)))
}

fn get_unread(forum: &Forum, unread: &HashMap<i64, UnreadCount>, config: &Config) -> Option<Unread> {
    let u = unread.get(&forum.forum_id)?;
    if u.messages <= 0 {
        return None;
    }

    Some(Unread {
        path: paths::forum_unread_url(config, Some(forum)),
        messages: u.messages,
    })
}
