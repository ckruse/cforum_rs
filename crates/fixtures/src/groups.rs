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
use cf_domains::forums::Forum;
use cf_domains::groups::{Group, GroupUser, Permission, PermissionType};
use sqlx::{Acquire, Postgres};

use crate::{ForumBuilder, UserBuilder};

#[derive(Debug, Default)]
pub struct GroupBuilder {
    name: Option<String>,
}

impl GroupBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Group
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let now = super::now();

        cf_query_builder::insert()
            .table("groups")
            .set("name", self.name.unwrap_or_else(|| format!("group-{}", super::next_id())))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build group fixture")
            .returning("*")
            .into_query_as::<Group>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert group fixture")
    }
}

#[derive(Debug, Default)]
pub struct GroupUserBuilder {
    group_id: Option<i64>,
    user_id: Option<i64>,
}

impl GroupUserBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn group(mut self, group: &Group) -> Self {
        self.group_id = Some(group.group_id);
        self
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub async fn create<'a, A>(self, db: A) -> GroupUser
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        let group_id = match self.group_id {
            Some(gid) => gid,
            None => GroupBuilder::new().create(&mut *conn).await.group_id,
        };

        let user_id = match self.user_id {
            Some(uid) => uid,
            None => UserBuilder::new().create(&mut *conn).await.user_id,
        };

        cf_query_builder::insert()
            .table("groups_users")
            .set("group_id", group_id)
            .and_then(|q| q.set("user_id", user_id))
            .expect("failed to build group user fixture")
            .returning("*")
            .into_query_as::<GroupUser>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert group user fixture")
    }
}

#[derive(Debug, Default)]
pub struct PermissionBuilder {
    group_id: Option<i64>,
    forum_id: Option<i64>,
    permission: Option<PermissionType>,
}

impl PermissionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn group(mut self, group: &Group) -> Self {
        self.group_id = Some(group.group_id);
        self
    }

    pub fn forum(mut self, forum: &Forum) -> Self {
        self.forum_id = Some(forum.forum_id);
        self
    }

    pub fn permission(mut self, permission: PermissionType) -> Self {
        self.permission = Some(permission);
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Permission
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        let group_id = match self.group_id {
            Some(gid) => gid,
            None => GroupBuilder::new().create(&mut *conn).await.group_id,
        };

        let forum_id = match self.forum_id {
            Some(fid) => fid,
            None => ForumBuilder::new().create(&mut *conn).await.forum_id,
        };

        cf_query_builder::insert()
            .table("forums_groups_permissions")
            .set("group_id", group_id)
            .and_then(|q| q.set("forum_id", forum_id))
            .and_then(|q| q.set("permission", self.permission.unwrap_or(PermissionType::Read)))
            .expect("failed to build permission fixture")
            .returning("*")
            .into_query_as::<Permission>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert permission fixture")
    }
}
