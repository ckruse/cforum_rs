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
use jiff_sqlx::DateTime;
use sqlx::{Acquire, Postgres};

#[derive(Debug)]
pub struct AuditEntryBuilder {
    relation: String,
    relid: i64,
    act: String,
    contents: serde_json::Value,
    user_id: Option<i64>,
    created_at: Option<DateTime>,
}

impl Default for AuditEntryBuilder {
    fn default() -> Self {
        Self {
            relation: "tags".to_owned(),
            relid: 1,
            act: "create".to_owned(),
            contents: serde_json::json!({}),
            user_id: None,
            created_at: None,
        }
    }
}

impl AuditEntryBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn relation(mut self, relation: impl Into<String>) -> Self {
        self.relation = relation.into();
        self
    }

    pub fn relid(mut self, relid: i64) -> Self {
        self.relid = relid;
        self
    }

    pub fn act(mut self, act: impl Into<String>) -> Self {
        self.act = act.into();
        self
    }

    pub fn contents(mut self, contents: serde_json::Value) -> Self {
        self.contents = contents;
        self
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn created_at(mut self, created_at: impl Into<DateTime>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> i64
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let created_at = self.created_at.unwrap_or_else(super::now);

        cf_query_builder::insert()
            .table("auditing")
            .set("relation", self.relation)
            .and_then(|q| q.set("relid", self.relid))
            .and_then(|q| q.set("act", self.act))
            .and_then(|q| q.set("contents", sqlx::types::Json(self.contents)))
            .and_then(|q| q.set("user_id", self.user_id))
            .and_then(|q| q.set("created_at", created_at))
            .expect("failed to build audit entry fixture")
            .returning("auditing_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert audit entry fixture")
    }
}
