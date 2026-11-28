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

use cf_domains::messages::Message;
use cf_domains::tags::Tag;
use cf_domains::tags::synonyms::Synonym;
use sqlx::{Acquire, Postgres};

use crate::MessageBuilder;

#[derive(Debug, Default)]
pub struct TagBuilder {
    tag_name: Option<String>,
    slug: Option<String>,
}

impl TagBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tag_name(mut self, tag_name: impl Into<String>) -> Self {
        self.tag_name = Some(tag_name.into());
        self
    }

    pub fn slug(mut self, slug: impl Into<String>) -> Self {
        self.slug = Some(slug.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Tag
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();
        let tag_name = self.tag_name.unwrap_or_else(|| format!("tag-{id}"));
        let slug = self.slug.unwrap_or_else(|| tag_name.clone());

        cf_query_builder::insert()
            .table("tags")
            .set("tag_name", tag_name)
            .and_then(|q| q.set("slug", slug))
            .expect("failed to build tag fixture")
            .returning("*")
            .into_query_as::<Tag>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert tag fixture")
    }
}

#[derive(Debug, Default)]
pub struct MessageTagBuilder {
    message_id: Option<i64>,
    tag_id: Option<i64>,
}

impl MessageTagBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tag(mut self, tag: &Tag) -> Self {
        self.tag_id = Some(tag.tag_id);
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

        let tag_id = match self.tag_id {
            Some(tid) => tid,
            None => {
                let tag = TagBuilder::new().create(&mut *conn).await;
                tag.tag_id
            }
        };

        let message_id = match self.message_id {
            Some(mid) => mid,
            None => {
                let message = MessageBuilder::new().create(&mut *conn).await;
                message.message_id
            }
        };

        cf_query_builder::insert()
            .table("messages_tags")
            .set("message_id", message_id)
            .and_then(|q| q.set("tag_id", tag_id))
            .expect("failed to build message tag fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert message tag fixture");
    }
}

#[derive(Debug, Default)]
pub struct TagSynonymBuilder {
    tag_id: Option<i64>,
    synonym: Option<String>,
}

impl TagSynonymBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tag(mut self, tag: &Tag) -> Self {
        self.tag_id = Some(tag.tag_id);
        self
    }

    pub fn synonym(mut self, synonym: impl Into<String>) -> Self {
        self.synonym = Some(synonym.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Synonym
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        let tag_id = match self.tag_id {
            Some(tid) => tid,
            None => TagBuilder::new().create(&mut *conn).await.tag_id,
        };

        let synonym = self.synonym.unwrap_or_else(|| format!("synonym-{}", super::next_id()));

        cf_query_builder::insert()
            .table("tag_synonyms")
            .set("tag_id", tag_id)
            .and_then(|q| q.set("synonym", synonym))
            .expect("failed to build tag synonym fixture")
            .returning("*")
            .into_query_as::<Synonym>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert tag synonym fixture")
    }
}
