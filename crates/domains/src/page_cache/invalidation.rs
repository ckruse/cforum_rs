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

use cf_core::{CoreError, time};

use super::Site;
use crate::AppState;
use crate::forums::Forum;
use crate::paths::MONTHS;
use crate::tags::Tag;
use crate::threads::Thread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ThreadPages {
    pub forum_id: i64,
    pub forum_slug: String,
    pub thread_id: i64,
    pub thread_slug: String,
    pub archive: Option<(i16, &'static str)>,
    pub removed_tags: Vec<String>,
    pub blog: bool,
}

impl ThreadPages {
    pub fn new(forum: &Forum, thread: &Thread, removed_tags: &[Tag]) -> Self {
        let archive = if thread.archived {
            let created_at = time::local(&thread.created_at);
            let month = MONTHS[usize::from(created_at.month().unsigned_abs()) - 1];
            Some((created_at.year(), month))
        } else {
            None
        };

        Self {
            forum_id: forum.forum_id,
            forum_slug: forum.slug.clone(),
            thread_id: thread.thread_id,
            thread_slug: thread.slug.clone(),
            archive,
            removed_tags: removed_tags.iter().map(|tag| tag.slug.clone()).collect(),
            blog: forum.host.is_some(),
        }
    }

    pub fn same_thread(&self, other: &Self) -> bool {
        self.forum_id == other.forum_id && self.thread_id == other.thread_id
    }

    pub fn merge(&mut self, other: Self) {
        for slug in other.removed_tags {
            if !self.removed_tags.contains(&slug) {
                self.removed_tags.push(slug);
            }
        }

        self.archive = self.archive.or(other.archive);
    }
}

pub(crate) async fn invalidate_thread_pages(state: &AppState, thread: &ThreadPages) -> Result<(), CoreError> {
    let mut tag_slugs = sqlx::query_scalar!(
        r#"
        SELECT DISTINCT t.slug
        FROM tags t
        JOIN messages_tags mt ON mt.tag_id = t.tag_id
        JOIN messages m ON m.message_id = mt.message_id
        WHERE m.thread_id = $1
        "#,
        thread.thread_id
    )
    .fetch_all(&state.pool)
    .await?;

    tag_slugs.extend(thread.removed_tags.iter().cloned());

    let mut paths = vec!["/".to_owned(), "/tags".to_owned()];

    for slug in &tag_slugs {
        paths.push(format!("/tags/{slug}"));
        paths.push(format!("/tags/{slug}/feed.atom"));
    }

    for prefix in [thread.forum_slug.as_str(), "all"] {
        paths.push(format!("/{prefix}"));
        paths.push(format!("/{prefix}/"));
        paths.push(format!("/{prefix}/unanswered"));

        for feed in ["atom", "rss"] {
            paths.push(format!("/{prefix}/feeds/{feed}"));
            paths.push(format!("/{prefix}/feeds/{feed}/{}", thread.thread_id));
        }

        if let Some((year, month)) = thread.archive {
            paths.push(format!("/{prefix}/archive"));
            paths.push(format!("/{prefix}/{year}"));
            paths.push(format!("/{prefix}/{year}/{month}"));
        }

        state
            .page_cache
            .invalidate_tree(Site::Forum, &format!("/{prefix}{}", thread.thread_slug))
            .await;
    }

    let paths = paths.iter().map(String::as_str).collect::<Vec<_>>();
    state.page_cache.invalidate(Site::Forum, &paths).await;

    if thread.blog {
        state.page_cache.invalidate_site(Site::Blog(thread.forum_id)).await;
    }

    Ok(())
}
