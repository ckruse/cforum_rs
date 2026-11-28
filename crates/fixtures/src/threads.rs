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

use cf_domains::accounts::User;
use cf_domains::forums::Forum;
use cf_domains::settings::OpenClose;
use cf_domains::threads::{Flags, Thread};
use jiff_sqlx::DateTime;
use sqlx::{Acquire, Postgres};

use crate::{ForumBuilder, MessageBuilder, UserBuilder};

#[derive(Debug, Default)]
pub struct ThreadBuilder {
    forum_id: Option<i64>,
    tid: Option<i64>,
    slug: Option<String>,
    archived: bool,
    sticky: bool,
    flags: Option<Flags>,
    created_at: Option<DateTime>,
    updated_at: Option<DateTime>,
    message: MessageBuilder,
}

impl ThreadBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn forum(mut self, forum: &Forum) -> Self {
        self.forum_id = Some(forum.forum_id);
        self
    }

    pub fn tid(mut self, tid: i64) -> Self {
        self.tid = Some(tid);
        self
    }

    pub fn slug(mut self, slug: impl Into<String>) -> Self {
        self.slug = Some(slug.into());
        self
    }

    pub fn archived(mut self, archived: bool) -> Self {
        self.archived = archived;
        self
    }

    pub fn sticky(mut self, sticky: bool) -> Self {
        self.sticky = sticky;
        self
    }

    pub fn flags(mut self, flags: Flags) -> Self {
        self.flags = Some(flags);
        self
    }

    pub fn created_at(mut self, created_at: impl Into<DateTime>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub fn updated_at(mut self, updated_at: impl Into<DateTime>) -> Self {
        self.updated_at = Some(updated_at.into());
        self
    }

    pub fn message(mut self, message: MessageBuilder) -> Self {
        self.message = message;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Thread
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut tx = db.begin().await.expect("failed to begin transaction");
        let id = super::next_id();
        let created_at = self.created_at.unwrap_or_else(super::now);
        let updated_at = self.updated_at.unwrap_or(created_at);

        let forum_id = match self.forum_id {
            Some(fid) => fid,
            None => ForumBuilder::new().create(&mut *tx).await.forum_id,
        };

        let message_id: i64 = sqlx::query_scalar("SELECT nextval('messages_message_id_seq')")
            .fetch_one(&mut *tx)
            .await
            .expect("failed to reserve message id");

        let thread_id: i64 = cf_query_builder::insert()
            .table("threads")
            .set("forum_id", forum_id)
            .and_then(|q| q.set("tid", self.tid))
            .and_then(|q| q.set("message_id", message_id))
            .and_then(|q| q.set("slug", self.slug.unwrap_or_else(|| format!("thread-{id}"))))
            .and_then(|q| q.set("archived", self.archived))
            .and_then(|q| q.set("sticky", self.sticky))
            .and_then(|q| q.set("flags", sqlx::types::Json(self.flags.unwrap_or_default())))
            .and_then(|q| q.set("created_at", created_at))
            .and_then(|q| q.set("updated_at", updated_at))
            .and_then(|q| q.set("latest_message", created_at))
            .expect("failed to build thread fixture")
            .returning("thread_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *tx)
            .await
            .expect("failed to insert thread fixture");

        self.message
            .root_of(message_id, thread_id, forum_id, created_at)
            .into_query()
            .expect("failed to build root message fixture")
            .into_query()
            .execute(&mut *tx)
            .await
            .expect("failed to insert root message fixture");

        let thread: Thread = sqlx::query_as("SELECT * FROM threads WHERE thread_id = $1")
            .bind(thread_id)
            .fetch_one(&mut *tx)
            .await
            .expect("failed to reload thread fixture");

        tx.commit().await.expect("failed to commit thread fixture");

        thread
    }
}

#[derive(Debug, Default)]
pub struct InvisibleThreadBuilder {
    user_id: Option<i64>,
    thread_id: Option<i64>,
}

impl InvisibleThreadBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn thread(mut self, thread: &Thread) -> Self {
        self.thread_id = Some(thread.thread_id);
        self
    }

    pub async fn create<'a, A>(self, db: A)
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        let user_id = match self.user_id {
            Some(uid) => uid,
            None => UserBuilder::new().create(&mut *conn).await.user_id,
        };

        let thread_id = match self.thread_id {
            Some(tid) => tid,
            None => ThreadBuilder::new().create(&mut *conn).await.thread_id,
        };

        cf_query_builder::insert()
            .table("invisible_threads")
            .set("user_id", user_id)
            .and_then(|q| q.set("thread_id", thread_id))
            .expect("failed to build invisible thread fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert invisible thread fixture");
    }
}

#[derive(Debug, Default)]
pub struct OpenedClosedThreadBuilder {
    user_id: Option<i64>,
    thread_id: Option<i64>,
    state: Option<OpenClose>,
}

impl OpenedClosedThreadBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn thread(mut self, thread: &Thread) -> Self {
        self.thread_id = Some(thread.thread_id);
        self
    }

    pub fn state(mut self, state: OpenClose) -> Self {
        self.state = Some(state);
        self
    }

    pub async fn create<'a, A>(self, db: A)
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        let user_id = match self.user_id {
            Some(uid) => uid,
            None => UserBuilder::new().create(&mut *conn).await.user_id,
        };

        let thread_id = match self.thread_id {
            Some(tid) => tid,
            None => ThreadBuilder::new().create(&mut *conn).await.thread_id,
        };

        cf_query_builder::insert()
            .table("opened_closed_threads")
            .set("user_id", user_id)
            .and_then(|q| q.set("thread_id", thread_id))
            .and_then(|q| q.set("state", self.state.unwrap_or(OpenClose::Closed)))
            .expect("failed to build opened/closed thread fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert opened/closed thread fixture");
    }
}
