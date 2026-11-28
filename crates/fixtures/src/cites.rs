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
use cf_domains::cites::Cite;
use cf_domains::messages::Message;
use jiff_sqlx::DateTime;
use sqlx::{Acquire, Postgres};

#[derive(Debug, Default)]
pub struct CiteBuilder {
    archived: bool,
    created_at: Option<DateTime>,
    user_id: Option<i64>,
    creator_user_id: Option<i64>,
    message_id: Option<i64>,
}

impl CiteBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn archived(mut self, archived: bool) -> Self {
        self.archived = archived;
        self
    }

    pub fn created_at(mut self, created_at: impl Into<DateTime>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn creator(mut self, creator: &User) -> Self {
        self.creator_user_id = Some(creator.user_id);
        self
    }

    pub fn message(mut self, message: &Message) -> Self {
        self.message_id = Some(message.message_id);
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Cite
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();
        let created_at = self.created_at.unwrap_or_else(super::now);

        cf_query_builder::insert()
            .table("cites")
            .set("url", format!("https://example.org/cite-{id}"))
            .and_then(|q| q.set("author", format!("author-{id}")))
            .and_then(|q| q.set("cite", format!("cite {id}")))
            .and_then(|q| q.set("archived", self.archived))
            .and_then(|q| q.set("created_at", created_at))
            .and_then(|q| q.set("updated_at", created_at))
            .and_then(|q| q.set("cite_date", created_at))
            .and_then(|q| q.set("user_id", self.user_id))
            .and_then(|q| q.set("creator_user_id", self.creator_user_id))
            .and_then(|q| q.set("message_id", self.message_id))
            .expect("failed to build cite fixture")
            .returning("*")
            .into_query_as::<Cite>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert cite fixture")
    }
}

#[derive(Debug, Default)]
pub struct CiteVoteBuilder {
    cite_id: Option<i64>,
    user_id: Option<i64>,
}

impl CiteVoteBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cite(mut self, cite: &Cite) -> Self {
        self.cite_id = Some(cite.cite_id);
        self
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub async fn create<'a, A>(self, db: A)
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let now = super::now();

        cf_query_builder::insert()
            .table("cites_votes")
            .set("cite_id", self.cite_id.expect("cite vote fixture needs a cite"))
            .and_then(|q| q.set("user_id", self.user_id.expect("cite vote fixture needs a user")))
            .and_then(|q| q.set("vote_type", 1))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build cite vote fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert cite vote fixture");
    }
}
