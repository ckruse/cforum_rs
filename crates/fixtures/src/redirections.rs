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

use sqlx::{Acquire, Postgres};

#[derive(Debug)]
pub struct RedirectionBuilder {
    path: Option<String>,
    destination: String,
    http_status: i32,
    comment: Option<String>,
}

impl Default for RedirectionBuilder {
    fn default() -> Self {
        Self {
            path: None,
            destination: "/".to_owned(),
            http_status: 301,
            comment: None,
        }
    }
}

impl RedirectionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn destination(mut self, destination: impl Into<String>) -> Self {
        self.destination = destination.into();
        self
    }

    pub fn http_status(mut self, http_status: i32) -> Self {
        self.http_status = http_status;
        self
    }

    pub fn comment(mut self, comment: impl Into<String>) -> Self {
        self.comment = Some(comment.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> i64
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let path = self.path.unwrap_or_else(|| format!("/redirect-{}", super::next_id()));

        cf_query_builder::insert()
            .table("redirections")
            .set("path", path)
            .and_then(|q| q.set("destination", self.destination))
            .and_then(|q| q.set("http_status", self.http_status))
            .and_then(|q| q.set("comment", self.comment))
            .expect("failed to build redirection fixture")
            .returning("redirection_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert redirection fixture")
    }
}
