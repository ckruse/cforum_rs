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
use cf_domains::messages::Message;
use sqlx::{Acquire, Postgres};

use crate::{MessageBuilder, UserBuilder};

#[derive(Debug)]
pub struct VoteBuilder {
    user_id: Option<i64>,
    message_id: Option<i64>,
    vtype: String,
}

impl Default for VoteBuilder {
    fn default() -> Self {
        Self {
            user_id: None,
            message_id: None,
            vtype: "upvote".to_owned(),
        }
    }
}

impl VoteBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn user_id(mut self, user_id: i64) -> Self {
        self.user_id = Some(user_id);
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

    pub fn vtype(mut self, vtype: impl Into<String>) -> Self {
        self.vtype = vtype.into();
        self
    }

    pub async fn create<'a, A>(self, db: A) -> i64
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
            .table("votes")
            .set("user_id", user_id)
            .and_then(|q| q.set("message_id", message_id))
            .and_then(|q| q.set("vtype", self.vtype))
            .and_then(|q| q.set("created_at", super::now()))
            .expect("failed to build vote fixture")
            .returning("vote_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert vote fixture")
    }
}

#[derive(Debug, Default)]
pub struct ScoreBuilder {
    user_id: Option<i64>,
    message_id: Option<i64>,
    vote_id: Option<i64>,
    value: i32,
}

impl ScoreBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn user_id(mut self, user_id: i64) -> Self {
        self.user_id = Some(user_id);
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

    pub fn vote_id(mut self, vote_id: i64) -> Self {
        self.vote_id = Some(vote_id);
        self
    }

    pub fn value(mut self, value: i32) -> Self {
        self.value = value;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> i64
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        let user_id = match self.user_id {
            Some(uid) => uid,
            None => UserBuilder::new().create(&mut *conn).await.user_id,
        };

        cf_query_builder::insert()
            .table("scores")
            .set("user_id", user_id)
            .and_then(|q| q.set("message_id", self.message_id))
            .and_then(|q| q.set("vote_id", self.vote_id))
            .and_then(|q| q.set("value", self.value))
            .and_then(|q| q.set("created_at", super::now()))
            .expect("failed to build score fixture")
            .returning("score_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert score fixture")
    }
}
