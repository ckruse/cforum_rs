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
use cf_domains::notifications::{Notification, ObjectType};
use cf_query_builder::InsertStatement;
use jiff_sqlx::DateTime;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

use crate::UserBuilder;

#[derive(Debug, Default)]
pub struct NotificationBuilder {
    recipient_id: Option<i64>,

    subject: Option<String>,
    description: Option<String>,

    is_read: bool,
    path: Option<String>,
    icon: Option<String>,

    oid: Option<i64>,
    otype: Option<ObjectType>,

    created_at: Option<DateTime>,
    updated_at: Option<DateTime>,
}

impl NotificationBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn recipient(mut self, recipient: &User) -> Self {
        self.recipient_id = Some(recipient.user_id);
        self
    }

    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn read(mut self, is_read: bool) -> Self {
        self.is_read = is_read;
        self
    }

    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn oid(mut self, oid: i64) -> Self {
        self.oid = Some(oid);
        self
    }

    pub fn otype(mut self, otype: ObjectType) -> Self {
        self.otype = Some(otype);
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

    pub async fn create<'a, A>(mut self, db: A) -> Notification
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        if self.recipient_id.is_none() {
            self.recipient_id = Some(UserBuilder::new().create(&mut *conn).await.user_id);
        }

        self.into_query()
            .expect("failed to build notification fixture")
            .into_query_as::<Notification>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert notification fixture")
    }

    fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let id = super::next_id();
        let created_at = self.created_at.unwrap_or_else(super::now);
        let updated_at = self.updated_at.unwrap_or(created_at);

        let q = cf_query_builder::insert()
            .table("notifications")
            .set("recipient_id", self.recipient_id.expect("notification fixture needs a recipient"))?
            .set("subject", self.subject.unwrap_or_else(|| format!("Notification {id}")))?
            .set("description", self.description)?
            .set("is_read", self.is_read)?
            .set("path", self.path.unwrap_or_else(|| format!("/notifications/{id}")))?
            .set("icon", self.icon)?
            .set("oid", self.oid.unwrap_or(id as i64))?
            .set("otype", self.otype.unwrap_or(ObjectType::Badge))?
            .set("created_at", created_at)?
            .set("updated_at", updated_at)?
            .returning("*");

        Ok(q)
    }
}
