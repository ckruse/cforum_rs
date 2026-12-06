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
use cf_domains::exports::UserExport;
use cf_query_builder::InsertStatement;
use jiff_sqlx::DateTime;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

use crate::UserBuilder;

#[derive(Debug, Default)]
pub struct UserExportBuilder {
    user_id: Option<i64>,
    file_name: Option<String>,
    created_at: Option<DateTime>,
    finished_at: Option<DateTime>,
    expires_at: Option<DateTime>,
}

impl UserExportBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn file_name(mut self, file_name: impl Into<String>) -> Self {
        self.file_name = Some(file_name.into());
        self
    }

    pub fn created_at(mut self, created_at: impl Into<DateTime>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub fn finished_at(mut self, finished_at: impl Into<DateTime>) -> Self {
        self.finished_at = Some(finished_at.into());
        self
    }

    pub fn expires_at(mut self, expires_at: impl Into<DateTime>) -> Self {
        self.expires_at = Some(expires_at.into());
        self
    }

    pub async fn create<'a, A>(mut self, db: A) -> UserExport
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        if self.user_id.is_none() {
            self.user_id = Some(UserBuilder::new().create(&mut *conn).await.user_id);
        }

        self.into_query()
            .expect("failed to build user export fixture")
            .into_query_as::<UserExport>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert user export fixture")
    }

    fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let q = cf_query_builder::insert()
            .table("user_exports")
            .set("user_id", self.user_id.expect("user export fixture needs a user"))?
            .set("file_name", self.file_name)?
            .set("created_at", self.created_at.unwrap_or_else(super::now))?
            .set("finished_at", self.finished_at)?
            .set("expires_at", self.expires_at)?
            .returning("*");

        Ok(q)
    }
}
