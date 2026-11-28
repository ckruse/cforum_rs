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
use cf_domains::messages::update::MessageVersion;
use cf_domains::messages::{Flags, Message, MessageFormat};
use cf_domains::threads::Thread;
use cf_query_builder::InsertStatement;
use jiff_sqlx::DateTime;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

use crate::{ThreadBuilder, UserBuilder};

#[derive(Debug, Default)]
pub struct MessageBuilder {
    message_id: Option<i64>,
    thread_id: Option<i64>,
    forum_id: Option<i64>,
    parent_id: Option<i64>,
    user_id: Option<i64>,
    mid: Option<i64>,

    upvotes: i32,
    downvotes: i32,

    draft: bool,
    deleted: bool,
    format: Option<MessageFormat>,
    flags: Option<Flags>,

    created_at: Option<DateTime>,
    updated_at: Option<DateTime>,

    author: Option<String>,
    uuid: Option<String>,
    ip: Option<String>,
    email: Option<String>,
    homepage: Option<String>,

    problematic_site: Option<String>,
    subject: Option<String>,
    content: Option<String>,

    editor_id: Option<i64>,
    edit_author: Option<String>,

    thumbnail: Option<String>,
    thumbnail_alt: Option<String>,
    excerpt: Option<String>,
}

impl MessageBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn thread(mut self, thread: &Thread) -> Self {
        self.thread_id = Some(thread.thread_id);
        self.forum_id = Some(thread.forum_id);
        self.parent_id = Some(thread.message_id);
        self
    }

    pub fn parent(mut self, parent: &Message) -> Self {
        self.thread_id = Some(parent.thread_id);
        self.forum_id = Some(parent.forum_id);
        self.parent_id = Some(parent.message_id);
        self
    }

    pub fn user_id(mut self, user_id: i64) -> Self {
        self.user_id = Some(user_id);
        self
    }

    pub fn mid(mut self, mid: i64) -> Self {
        self.mid = Some(mid);
        self
    }

    pub fn upvotes(mut self, upvotes: i32) -> Self {
        self.upvotes = upvotes;
        self
    }

    pub fn downvotes(mut self, downvotes: i32) -> Self {
        self.downvotes = downvotes;
        self
    }

    pub fn draft(mut self, draft: bool) -> Self {
        self.draft = draft;
        self
    }

    pub fn deleted(mut self, deleted: bool) -> Self {
        self.deleted = deleted;
        self
    }

    pub fn format(mut self, format: MessageFormat) -> Self {
        self.format = Some(format);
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

    pub fn author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }

    pub fn uuid(mut self, uuid: impl Into<String>) -> Self {
        self.uuid = Some(uuid.into());
        self
    }

    pub fn ip(mut self, ip: impl Into<String>) -> Self {
        self.ip = Some(ip.into());
        self
    }

    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    pub fn homepage(mut self, homepage: impl Into<String>) -> Self {
        self.homepage = Some(homepage.into());
        self
    }

    pub fn problematic_site(mut self, problematic_site: impl Into<String>) -> Self {
        self.problematic_site = Some(problematic_site.into());
        self
    }

    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    pub fn content(mut self, content: impl Into<String>) -> Self {
        self.content = Some(content.into());
        self
    }

    pub fn editor_id(mut self, editor_id: i64) -> Self {
        self.editor_id = Some(editor_id);
        self
    }

    pub fn edit_author(mut self, edit_author: impl Into<String>) -> Self {
        self.edit_author = Some(edit_author.into());
        self
    }

    pub fn thumbnail(mut self, thumbnail: impl Into<String>) -> Self {
        self.thumbnail = Some(thumbnail.into());
        self
    }

    pub fn thumbnail_alt(mut self, thumbnail_alt: impl Into<String>) -> Self {
        self.thumbnail_alt = Some(thumbnail_alt.into());
        self
    }

    pub fn excerpt(mut self, excerpt: impl Into<String>) -> Self {
        self.excerpt = Some(excerpt.into());
        self
    }

    pub async fn create<'a, A>(mut self, db: A) -> Message
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        if self.thread_id.is_none() {
            let thread = ThreadBuilder::new().create(&mut *conn).await;
            self = self.thread(&thread);
        }

        self.into_query()
            .expect("failed to build message fixture")
            .into_query_as::<Message>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert message fixture")
    }

    pub(crate) fn root_of(mut self, message_id: i64, thread_id: i64, forum_id: i64, created_at: DateTime) -> Self {
        self.message_id = Some(message_id);
        self.thread_id = Some(thread_id);
        self.forum_id = Some(forum_id);
        self.parent_id = None;
        self.created_at = Some(self.created_at.unwrap_or(created_at));
        self
    }

    pub(crate) fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let id = super::next_id();
        let created_at = self.created_at.unwrap_or_else(super::now);
        let updated_at = self.updated_at.unwrap_or(created_at);

        let mut q = cf_query_builder::insert().table("messages");

        if let Some(message_id) = self.message_id {
            q = q.set("message_id", message_id)?;
        }

        let q = q
            .set("thread_id", self.thread_id.expect("message fixture needs a thread"))?
            .set("forum_id", self.forum_id.expect("message fixture needs a forum"))?
            .set("parent_id", self.parent_id)?
            .set("user_id", self.user_id)?
            .set("mid", self.mid)?
            .set("upvotes", self.upvotes)?
            .set("downvotes", self.downvotes)?
            .set("draft", self.draft)?
            .set("deleted", self.deleted)?
            .set("format", self.format.unwrap_or(MessageFormat::Markdown))?
            .set("flags", sqlx::types::Json(self.flags.unwrap_or_default()))?
            .set("created_at", created_at)?
            .set("updated_at", updated_at)?
            .set("author", self.author.unwrap_or_else(|| format!("Author {id}")))?
            .set("uuid", self.uuid)?
            .set("ip", self.ip)?
            .set("email", self.email)?
            .set("homepage", self.homepage)?
            .set("problematic_site", self.problematic_site)?
            .set("subject", self.subject.unwrap_or_else(|| format!("Subject {id}")))?
            .set("content", self.content.unwrap_or_else(|| format!("Content {id}")))?
            .set("editor_id", self.editor_id)?
            .set("edit_author", self.edit_author)?
            .set("thumbnail", self.thumbnail)?
            .set("thumbnail_alt", self.thumbnail_alt)?
            .set("excerpt", self.excerpt)?
            .returning("*");

        Ok(q)
    }
}

#[derive(Debug, Default)]
pub struct ReadMessageBuilder {
    user_id: Option<i64>,
    message_id: Option<i64>,
}

impl ReadMessageBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn message(mut self, message: &Message) -> Self {
        self.message_id = Some(message.message_id);
        self
    }

    pub fn message_id(mut self, message_id: i64) -> Self {
        self.message_id = Some(message_id);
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

        let message_id = match self.message_id {
            Some(mid) => mid,
            None => MessageBuilder::new().create(&mut *conn).await.message_id,
        };

        cf_query_builder::insert()
            .table("read_messages")
            .set("user_id", user_id)
            .and_then(|q| q.set("message_id", message_id))
            .expect("failed to build read message fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert read message fixture");
    }
}

#[derive(Debug, Default)]
pub struct SubscriptionBuilder {
    user_id: Option<i64>,
    message_id: Option<i64>,
}

impl SubscriptionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn message(mut self, message: &Message) -> Self {
        self.message_id = Some(message.message_id);
        self
    }

    pub fn message_id(mut self, message_id: i64) -> Self {
        self.message_id = Some(message_id);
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

        let message_id = match self.message_id {
            Some(mid) => mid,
            None => MessageBuilder::new().create(&mut *conn).await.message_id,
        };

        cf_query_builder::insert()
            .table("subscriptions")
            .set("user_id", user_id)
            .and_then(|q| q.set("message_id", message_id))
            .expect("failed to build subscription fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert subscription fixture");
    }
}

#[derive(Debug, Default)]
pub struct InterestingMessageBuilder {
    user_id: Option<i64>,
    message_id: Option<i64>,
}

impl InterestingMessageBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn message(mut self, message: &Message) -> Self {
        self.message_id = Some(message.message_id);
        self
    }

    pub fn message_id(mut self, message_id: i64) -> Self {
        self.message_id = Some(message_id);
        self
    }

    pub async fn create<'a, A>(self, db: A)
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let now = super::now();

        let user_id = match self.user_id {
            Some(uid) => uid,
            None => UserBuilder::new().create(&mut *conn).await.user_id,
        };

        let message_id = match self.message_id {
            Some(mid) => mid,
            None => MessageBuilder::new().create(&mut *conn).await.message_id,
        };

        cf_query_builder::insert()
            .table("interesting_messages")
            .set("user_id", user_id)
            .and_then(|q| q.set("message_id", message_id))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build interesting message fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert interesting message fixture");
    }
}

#[derive(Debug, Default)]
pub struct MessageVersionBuilder {
    message_id: Option<i64>,
}

impl MessageVersionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn message(mut self, message: &Message) -> Self {
        self.message_id = Some(message.message_id);
        self
    }

    pub async fn create<'a, A>(self, db: A) -> MessageVersion
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();

        let message_id = match self.message_id {
            Some(mid) => mid,
            None => MessageBuilder::new().create(&mut *conn).await.message_id,
        };

        cf_query_builder::insert()
            .table("message_versions")
            .set("message_id", message_id)
            .and_then(|q| q.set("subject", format!("subject {id}")))
            .and_then(|q| q.set("content", format!("content {id}")))
            .and_then(|q| q.set("author", format!("author-{id}")))
            .and_then(|q| q.set("created_at", super::now()))
            .expect("failed to build message version fixture")
            .returning("*")
            .into_query_as::<MessageVersion>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert message version fixture")
    }
}
