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

use cf_domains::forums::{Forum, ForumType};
use cf_domains::groups::AccessLevel;
use jiff_sqlx::DateTime;
use sqlx::{Acquire, Postgres};

#[derive(Debug, Default)]
pub struct ForumBuilder {
    slug: Option<String>,
    name: Option<String>,
    description: Option<String>,
    guest_access: Option<AccessLevel>,
    user_access: Option<AccessLevel>,
    forum_type: Option<ForumType>,
    visible: Option<bool>,
    active: Option<bool>,
    position: Option<i32>,
    in_deletion: bool,
    host: Option<String>,
    created_at: Option<DateTime>,
}

impl ForumBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn slug(mut self, slug: impl Into<String>) -> Self {
        self.slug = Some(slug.into());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn guest_access(mut self, guest_access: AccessLevel) -> Self {
        self.guest_access = Some(guest_access);
        self
    }

    pub fn user_access(mut self, user_access: AccessLevel) -> Self {
        self.user_access = Some(user_access);
        self
    }

    pub fn forum_type(mut self, forum_type: ForumType) -> Self {
        self.forum_type = Some(forum_type);
        self
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = Some(visible);
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = Some(active);
        self
    }

    pub fn position(mut self, position: i32) -> Self {
        self.position = Some(position);
        self
    }

    pub fn in_deletion(mut self, in_deletion: bool) -> Self {
        self.in_deletion = in_deletion;
        self
    }

    pub fn host(mut self, host: impl Into<String>) -> Self {
        self.host = Some(host.into());
        self
    }

    pub fn created_at(mut self, created_at: impl Into<DateTime>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Forum
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();
        let now = super::now();
        let name = self.name.unwrap_or_else(|| format!("Forum {id}"));

        cf_query_builder::insert()
            .table("forums")
            .set("slug", self.slug.unwrap_or_else(|| format!("forum-{id}")))
            .and_then(|q| q.set("short_name", name.clone()))
            .and_then(|q| q.set("name", name))
            .and_then(|q| q.set("description", self.description))
            .and_then(|q| q.set("guest_access", self.guest_access.unwrap_or(AccessLevel::None)))
            .and_then(|q| q.set("user_access", self.user_access.unwrap_or(AccessLevel::None)))
            .and_then(|q| q.set("type", self.forum_type.unwrap_or(ForumType::Forum)))
            .and_then(|q| q.set("visible", self.visible.unwrap_or(true)))
            .and_then(|q| q.set("active", self.active.unwrap_or(true)))
            .and_then(|q| q.set("position", self.position.unwrap_or(0)))
            .and_then(|q| q.set("in_deletion", self.in_deletion))
            .and_then(|q| q.set("host", self.host))
            .and_then(|q| q.set("created_at", self.created_at.unwrap_or(now)))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build forum fixture")
            .returning("*")
            .into_query_as::<Forum>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert forum fixture")
    }
}
