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
use cf_domains::priv_messages::PrivMessage;
use cf_query_builder::InsertStatement;
use jiff_sqlx::DateTime;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

use crate::UserBuilder;

#[derive(Debug, Default)]
pub struct PrivMessageBuilder {
    owner_id: Option<i64>,
    thread_id: Option<i64>,

    sender_name: Option<String>,
    sender_id: Option<i64>,

    recipient_id: Option<i64>,
    recipient_name: Option<String>,

    is_read: bool,

    subject: Option<String>,
    body: Option<String>,

    created_at: Option<DateTime>,
    updated_at: Option<DateTime>,
}

impl PrivMessageBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn owner(mut self, owner: &User) -> Self {
        self.owner_id = Some(owner.user_id);
        self
    }

    pub fn thread_id(mut self, thread_id: i64) -> Self {
        self.thread_id = Some(thread_id);
        self
    }

    pub fn sender_name(mut self, sender_name: impl Into<String>) -> Self {
        self.sender_name = Some(sender_name.into());
        self
    }

    pub fn sender_id(mut self, sender_id: i64) -> Self {
        self.sender_id = Some(sender_id);
        self
    }

    pub fn recipient_id(mut self, recipient_id: i64) -> Self {
        self.recipient_id = Some(recipient_id);
        self
    }

    pub fn recipient_name(mut self, recipient_name: impl Into<String>) -> Self {
        self.recipient_name = Some(recipient_name.into());
        self
    }

    pub fn read(mut self, is_read: bool) -> Self {
        self.is_read = is_read;
        self
    }

    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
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

    pub async fn create<'a, A>(mut self, db: A) -> PrivMessage
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        if self.owner_id.is_none() {
            self.owner_id = Some(UserBuilder::new().create(&mut *conn).await.user_id);
        }

        self.into_query()
            .expect("failed to build priv message fixture")
            .into_query_as::<PrivMessage>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert priv message fixture")
    }

    fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let id = super::next_id();
        let created_at = self.created_at.unwrap_or_else(super::now);
        let updated_at = self.updated_at.unwrap_or(created_at);

        let mut q = cf_query_builder::insert().table("priv_messages");

        if let Some(thread_id) = self.thread_id {
            q = q.set("thread_id", thread_id)?;
        }

        let q = q
            .set("owner_id", self.owner_id.expect("priv message fixture needs an owner"))?
            .set("sender_name", self.sender_name.unwrap_or_else(|| format!("sender-{id}")))?
            .set("sender_id", self.sender_id)?
            .set("recipient_id", self.recipient_id)?
            .set("recipient_name", self.recipient_name.unwrap_or_else(|| format!("recipient-{id}")))?
            .set("is_read", self.is_read)?
            .set("subject", self.subject.unwrap_or_else(|| format!("Mail {id}")))?
            .set("body", self.body.unwrap_or_else(|| format!("Body {id}")))?
            .set("created_at", created_at)?
            .set("updated_at", updated_at)?
            .returning("*");

        Ok(q)
    }
}
