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

use cf_core::CoreError;
use cf_query_builder as sql;
use jiff_sqlx::DateTime;
use sqlx::PgPool;

use super::{DEFAULT_THREADS_LIMIT, Thread, ThreadPage, load_messages, load_root_messages, load_tags};
use crate::pagination::checked_page_count;
use crate::settings::SortThreads;
use crate::visibility::{Deleted, Visibility};

#[derive(Debug, Clone)]
pub struct ThreadQuery {
    visibility: Visibility,
    slug: Option<String>,
    tid: Option<i64>,
    thread_id: Option<i64>,
    message_id: Option<i64>,
    include_archived: bool,
    hide_invisible: bool,
    only_invisible: bool,
    hide_read: bool,
    unanswered: bool,
    sticky: Option<bool>,
    sticky_on_top: bool,
    created_from: Option<DateTime>,
    created_to: Option<DateTime>,
    before: Option<(DateTime, i64)>,
    after: Option<(DateTime, i64)>,
    tag_id: Option<i64>,
    order: SortThreads,
    sticky_first: bool,
    limit: Option<i64>,
    with_messages: bool,
    roots_only: bool,
    with_tags: bool,
}

impl Default for ThreadQuery {
    fn default() -> Self {
        Self {
            visibility: Visibility::default(),
            slug: None,
            tid: None,
            thread_id: None,
            message_id: None,
            include_archived: true,
            hide_invisible: true,
            only_invisible: false,
            hide_read: false,
            unanswered: false,
            sticky: None,
            sticky_on_top: true,
            created_from: None,
            created_to: None,
            before: None,
            after: None,
            tag_id: None,
            order: SortThreads::NewestFirst,
            sticky_first: false,
            limit: None,
            with_messages: false,
            roots_only: false,
            with_tags: false,
        }
    }
}

impl ThreadQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn visibility(mut self, visibility: Visibility) -> Self {
        self.visibility = visibility;
        self
    }

    pub fn forums(mut self, forum_ids: Vec<i64>) -> Self {
        self.visibility.forum_ids = forum_ids;
        self
    }

    pub fn user_id(mut self, user_id: Option<i64>) -> Self {
        self.visibility.user_id = user_id;
        self
    }

    pub fn view_all_forums(mut self, forum_ids: Vec<i64>) -> Self {
        self.visibility.view_all_forum_ids = forum_ids;
        self
    }

    pub fn deleted(mut self, deleted: Deleted) -> Self {
        self.visibility.deleted = deleted;
        self
    }

    pub fn slug(mut self, slug: impl Into<String>) -> Self {
        self.slug = Some(slug.into());
        self
    }

    pub fn tid(mut self, tid: i64) -> Self {
        self.tid = Some(tid);
        self
    }

    pub fn thread_id(mut self, thread_id: i64) -> Self {
        self.thread_id = Some(thread_id);
        self
    }

    pub fn message_id(mut self, message_id: i64) -> Self {
        self.message_id = Some(message_id);
        self
    }

    pub fn include_archived(mut self, include_archived: bool) -> Self {
        self.include_archived = include_archived;
        self
    }

    pub fn hide_invisible(mut self, hide_invisible: bool) -> Self {
        self.hide_invisible = hide_invisible;
        self
    }

    pub fn only_invisible(mut self, only_invisible: bool) -> Self {
        self.only_invisible = only_invisible;
        self
    }

    pub fn hide_read(mut self, hide_read: bool) -> Self {
        self.hide_read = hide_read;
        self
    }

    pub fn unanswered(mut self, unanswered: bool) -> Self {
        self.unanswered = unanswered;
        self
    }

    pub fn sticky_on_top(mut self, sticky_on_top: bool) -> Self {
        self.sticky_on_top = sticky_on_top;
        self
    }

    pub fn created_between(mut self, from: DateTime, to: DateTime) -> Self {
        self.created_from = Some(from);
        self.created_to = Some(to);
        self
    }

    pub fn created_before(mut self, thread: &Thread) -> Self {
        self.before = Some((thread.created_at, thread.thread_id));
        self
    }

    pub fn created_after(mut self, thread: &Thread) -> Self {
        self.after = Some((thread.created_at, thread.thread_id));
        self
    }

    pub fn tag_id(mut self, tag_id: i64) -> Self {
        self.tag_id = Some(tag_id);
        self
    }

    pub fn order(mut self, order: SortThreads) -> Self {
        self.order = order;
        self
    }

    pub fn sticky_first(mut self, sticky_first: bool) -> Self {
        self.sticky_first = sticky_first;
        self
    }

    pub fn limit(mut self, limit: i64) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn with_messages(mut self, with_messages: bool) -> Self {
        self.with_messages = with_messages;
        self
    }

    pub fn roots_only(mut self, roots_only: bool) -> Self {
        self.roots_only = roots_only;
        self
    }

    pub fn with_tags(mut self, with_tags: bool) -> Self {
        self.with_tags = with_tags;
        self
    }

    pub fn build(&self) -> Result<sql::SelectStatement, CoreError> {
        let mut query = self.build_filtered()?;

        if self.sticky_first {
            query = query.order_by("t.sticky DESC");
        }

        query = match self.order {
            SortThreads::Ascending => query.order_by("t.created_at ASC").order_by("t.thread_id ASC"),
            SortThreads::Descending => query.order_by("t.created_at DESC").order_by("t.thread_id DESC"),
            SortThreads::NewestFirst => query.order_by("t.latest_message DESC").order_by("t.thread_id DESC"),
        };

        if let Some(limit) = self.limit {
            query = query.limit(limit);
        }

        Ok(query)
    }

    fn build_filtered(&self) -> Result<sql::SelectStatement, CoreError> {
        let vis = &self.visibility;

        let query = sql::select()
            .select("t.*")
            .from("threads t")
            .inner_join("messages root", "root.message_id = t.message_id");

        let mut query = vis
            .restrict_messages(query, "root")?
            .and_where_with_args("t.forum_id = ANY($n)", vec![vis.forum_ids.clone()])?;

        if let Some(user_id) = vis.user_id {
            query = query.select_with_args(
                "(SELECT o.state FROM opened_closed_threads o WHERE o.thread_id = t.thread_id AND o.user_id = $n) AS \
                 open_state",
                vec![user_id],
            )?;

            if !self.hide_invisible {
                query = query.select_with_args(
                    "EXISTS (SELECT 1 FROM invisible_threads i WHERE i.thread_id = t.thread_id AND i.user_id = $n) AS \
                     is_invisible",
                    vec![user_id],
                )?;
            }

            if self.hide_invisible && !vis.view_all() {
                query = query.and_where_with_args(
                    "NOT EXISTS (SELECT 1 FROM invisible_threads i WHERE i.thread_id = t.thread_id AND i.user_id = $n)",
                    vec![user_id],
                )?;
            }

            if self.only_invisible {
                query = query.and_where_with_args(
                    "EXISTS (SELECT 1 FROM invisible_threads i WHERE i.thread_id = t.thread_id AND i.user_id = $n)",
                    vec![user_id],
                )?;
            }
        }

        if !self.include_archived {
            query = query.and_where("NOT t.archived");
        }

        if let Some(from) = self.created_from {
            query = query.and_where_with_args("t.created_at >= $n", vec![from])?;
        }

        if let Some(to) = self.created_to {
            query = query.and_where_with_args("t.created_at < $n", vec![to])?;
        }

        if let Some((created_at, thread_id)) = self.before {
            let n = query.add_arg(created_at)?;
            let m = query.add_arg(thread_id)?;
            query = query.and_where(sql::assert_sql_safe(format!("(t.created_at, t.thread_id) < (${n}, ${m})")));
        }

        if let Some((created_at, thread_id)) = self.after {
            let n = query.add_arg(created_at)?;
            let m = query.add_arg(thread_id)?;
            query = query.and_where(sql::assert_sql_safe(format!("(t.created_at, t.thread_id) > (${n}, ${m})")));
        }

        if let Some(tag_id) = self.tag_id {
            query = query.and_where_with_args(
                "EXISTS (SELECT 1 FROM messages_tags mt WHERE mt.message_id = t.message_id AND mt.tag_id = $n)",
                vec![tag_id],
            )?;
        }

        if let Some(slug) = &self.slug {
            query = query.and_where_with_args("t.slug = $n", vec![slug.clone()])?;
        }

        if let Some(tid) = self.tid {
            query = query.and_where_with_args("t.tid = $n", vec![tid])?;
        }

        if let Some(thread_id) = self.thread_id {
            query = query.and_where_with_args("t.thread_id = $n", vec![thread_id])?;
        }

        if let Some(message_id) = self.message_id {
            query = query
                .inner_join("messages m", "m.thread_id = t.thread_id")
                .and_where_with_args("m.message_id = $n", vec![message_id])?;
            query = vis.restrict_messages(query, "m")?;
        }

        if self.unanswered {
            query = self.filter_unanswered(query)?;
        }

        if self.hide_read {
            query = self.filter_read(query)?;
        }

        match self.sticky {
            Some(true) => query = query.and_where("t.sticky"),
            Some(false) => query = query.and_where("NOT t.sticky"),
            None => {}
        }

        Ok(query)
    }

    fn filter_unanswered(&self, query: sql::SelectStatement) -> Result<sql::SelectStatement, CoreError> {
        let vis = &self.visibility;

        let mut query = query.and_where("NOT root.deleted").and_where(
            r#"
            NOT (
                CASE
                WHEN root.flags ? 'no-answer-admin' THEN root.flags->>'no-answer-admin' = 'yes'
                ELSE COALESCE(root.flags->>'no-answer' = 'yes', false)
                END
            )
            "#,
        );

        let answers = Visibility {
            deleted: Deleted::Hide,
            ..vis.clone()
        };

        let visible = answers.message_condition(&mut query, "a")?;

        Ok(query.and_where(sql::assert_sql_safe(format!(
            "NOT EXISTS (SELECT 1 FROM messages a WHERE a.thread_id = t.thread_id AND a.parent_id IS NOT NULL AND \
             {visible})"
        ))))
    }

    fn filter_read(&self, query: sql::SelectStatement) -> Result<sql::SelectStatement, CoreError> {
        let vis = &self.visibility;

        if vis.view_all() {
            return Ok(query);
        }

        let Some(user_id) = vis.user_id else {
            return Ok(query);
        };

        Ok(query.and_where_with_args(
            r#"
            EXISTS (
                SELECT 1
                FROM messages um
                WHERE
                    um.thread_id = t.thread_id
                    AND NOT um.deleted
                    AND (NOT um.draft OR um.user_id = $n)
                    AND NOT EXISTS (SELECT 1 FROM read_messages r WHERE r.message_id = um.message_id AND r.user_id = $n)
            )
            "#,
            vec![user_id, user_id],
        )?)
    }

    #[tracing::instrument(name = "threads.fetch_optional", skip_all)]
    pub async fn fetch_optional(&self, db: &PgPool) -> Result<Option<Thread>, CoreError> {
        let thread: Option<Thread> = self.build()?.into_query_as().fetch_optional(db).await?;

        let Some(thread) = thread else {
            return Ok(None);
        };

        let mut threads = [thread];
        self.load_relations(&mut threads, db).await?;

        let [thread] = threads;
        Ok(Some(thread))
    }

    #[tracing::instrument(name = "threads.fetch_all", skip_all)]
    pub async fn fetch_all(&self, db: &PgPool) -> Result<Vec<Thread>, CoreError> {
        let mut threads: Vec<Thread> = self.build()?.into_query_as().fetch_all(db).await?;
        self.load_relations(&mut threads, db).await?;

        Ok(threads)
    }

    #[tracing::instrument(name = "threads.fetch_page", skip_all)]
    pub async fn fetch_page(
        &self,
        page: Option<i64>,
        per_page: Option<i64>,
        db: &PgPool,
    ) -> Result<Option<ThreadPage>, CoreError> {
        let mut normal_query = self.clone();
        normal_query.limit = None;

        let sticky_threads: Vec<Thread> = if self.sticky_on_top {
            let mut sticky_query = self.clone();
            sticky_query.sticky = Some(true);
            sticky_query.limit = None;
            normal_query.sticky = Some(false);

            sticky_query.build()?.into_query_as().fetch_all(db).await?
        } else {
            vec![]
        };

        let page = page.unwrap_or(1);
        let mut q = normal_query.build()?;

        let (total, pages, per_page) = if let Some(per_page) = per_page {
            let mut limit = per_page - sticky_threads.len() as i64;
            if limit <= 0 {
                limit = DEFAULT_THREADS_LIMIT;
            }

            let total: i64 = sql::select()
                .with_cte("base", normal_query.build_filtered()?)?
                .select("COUNT(*)")
                .from("base")
                .into_query_scalar()
                .fetch_one(db)
                .await?;

            let Some(pages) = checked_page_count(total, limit, page) else {
                return Ok(None);
            };

            q = q.limit(limit).offset((page - 1) * limit);

            (Some(total), pages, Some(limit))
        } else {
            if page > 1 {
                return Ok(None);
            }

            (None, 1, None)
        };

        let threads: Vec<Thread> = q.into_query_as().fetch_all(db).await?;
        let total = total.unwrap_or(threads.len() as i64);
        let per_page = per_page.unwrap_or(total);

        let mut threads = [sticky_threads, threads].concat();
        self.load_relations(&mut threads, db).await?;

        Ok(Some(ThreadPage {
            threads,
            total,
            pages,
            per_page,
        }))
    }

    #[tracing::instrument(name = "threads.fetch_latest_per_forum", skip_all)]
    pub async fn fetch_latest_per_forum(&self, per_forum: i64, db: &PgPool) -> Result<Vec<Thread>, CoreError> {
        let inner = self
            .clone()
            .limit(per_forum)
            .build()?
            .and_where("t.forum_id = f.forum_id");

        let mut threads: Vec<Thread> = sql::select()
            .select("t.*")
            .from("forums f")
            .cross_join_lateral(inner, "t")?
            .and_where_with_args("f.forum_id = ANY($n)", vec![self.visibility.forum_ids.clone()])?
            .order_by("t.latest_message DESC")
            .order_by("t.thread_id DESC")
            .into_query_as()
            .fetch_all(db)
            .await?;

        self.load_relations(&mut threads, db).await?;

        Ok(threads)
    }

    async fn load_relations(&self, threads: &mut [Thread], db: &PgPool) -> Result<(), CoreError> {
        if !self.with_messages && !self.with_tags {
            return Ok(());
        }

        let mut conn = db.acquire().await?;

        if self.roots_only {
            load_root_messages(threads, &self.visibility, &mut conn).await?;
        } else {
            load_messages(threads, &self.visibility, &mut conn).await?;
        }

        if self.with_tags {
            load_tags(threads, &mut *conn).await?;
        }

        Ok(())
    }
}
