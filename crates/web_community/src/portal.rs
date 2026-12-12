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

use std::collections::HashMap;
use std::sync::Arc;

use askama::Template;
use askama_web::WebTemplate;
use axum::debug_handler;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use cf_domains::forums::Forum;
use cf_domains::messages::{self, UnreadCount};
use cf_domains::page_cache::CachePolicy;
use cf_domains::settings::SortThreads;
use cf_domains::threads::on_this_day::{self, OnThisDay};
use cf_domains::threads::{Thread, ThreadQuery};
use cf_domains::visibility::{Deleted, Visibility};
use cf_domains::{AppState, advent};

use crate::error::WebError;
use crate::middlewares::context::Ctx;
use crate::views::advent::{self as advent_views, Teaser};
use crate::{helpers, page_cache, paths};

const THREADS_PER_FORUM: i64 = 3;
const UNANSWERED: i64 = 3;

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
    advent: Option<Teaser>,
    on_this_day: Option<Arc<OnThisDay>>,
    review: Option<i16>,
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
        view_all_forum_ids: ctx.view_all_forum_ids(),
    };

    let query = ThreadQuery::new()
        .visibility(visibility.clone())
        .include_archived(false)
        .with_messages(true);
    let unanswered_query = query
        .clone()
        .unanswered(true)
        .sticky_first(true)
        .order(SortThreads::Descending)
        .limit(UNANSWERED);

    let advent_window = advent_views::teaser_window(cf_core::time::today());
    let has_advent_entry = async {
        match &advent_window {
            Some(window) => advent::exists_between(window.from, window.until, &state.pool).await,
            None => Ok(false),
        }
    };

    let (latest, unanswered, unread, has_advent_entry) = tokio::try_join!(
        query.fetch_latest_per_forum(THREADS_PER_FORUM, &state.pool),
        unanswered_query.fetch_all(&state.pool),
        messages::count_unread_by_forum(&visibility, &state.pool),
        has_advent_entry,
    )?;

    let on_this_day = state.on_this_day().await;

    let unread_total = user_id.map(|_| UnreadCount {
        threads: unread.values().map(|u| u.threads).sum(),
        messages: unread.values().map(|u| u.messages).sum(),
    });

    let mut sections = Vec::with_capacity(forums.len() + 2);

    sections.push(Section {
        id: "portal-all".to_owned(),
        title: "alle Foren".to_owned(),
        path: paths::forum_url(&ctx, None),
        all_suffix: " in allen Foren".to_owned(),
        unread: unread_total.filter(|u| u.messages > 0).map(|u| Unread {
            path: paths::forum_unread_url(&ctx, None),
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
            path: paths::forum_url(&ctx, Some(forum)),
            all_suffix: format!(" in {}", forum.name),
            unread: get_unread(forum, &unread, &ctx),
            threads: by_forum.remove(&forum.forum_id).unwrap_or_default(),
        });
    }

    sections.push(Section {
        id: "portal-unanswered".to_owned(),
        title: "Threads ohne Antwort".to_owned(),
        path: paths::unanswered_url(&ctx, None),
        all_suffix: " ohne Antwort".to_owned(),
        unread: None,
        threads: unanswered,
    });

    let response = Index {
        ctx: ctx.clone(),
        title: "Übersicht",
        unread_total,
        review: cf_domains::reviews::teaser_year(cf_core::time::today()),
        advent: advent_window
            .filter(|_| has_advent_entry)
            .map(|window| advent_views::teaser(&ctx.config, window)),
        sections,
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

fn get_unread(forum: &Forum, unread: &HashMap<i64, UnreadCount>, ctx: &Ctx) -> Option<Unread> {
    let u = unread.get(&forum.forum_id)?;
    if u.messages <= 0 {
        return None;
    }

    Some(Unread {
        path: paths::forum_unread_url(ctx, Some(forum)),
        messages: u.messages,
    })
}
