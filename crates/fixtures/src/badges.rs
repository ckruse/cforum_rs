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
use cf_domains::badges::{Badge, BadgeGroupRecord, BadgeMedalType, BadgeType, BadgeUser};
use sqlx::{Acquire, Postgres};

use crate::UserBuilder;

#[derive(Debug, Default)]
pub struct BadgeBuilder {
    name: Option<String>,
    slug: Option<String>,
    badge_type: Option<BadgeType>,
    medal_type: Option<BadgeMedalType>,
    score_needed: Option<i32>,
}

impl BadgeBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn slug(mut self, slug: impl Into<String>) -> Self {
        self.slug = Some(slug.into());
        self
    }

    pub fn badge_type(mut self, badge_type: BadgeType) -> Self {
        self.badge_type = Some(badge_type);
        self
    }

    pub fn medal_type(mut self, medal_type: BadgeMedalType) -> Self {
        self.medal_type = Some(medal_type);
        self
    }

    pub fn score_needed(mut self, score_needed: Option<i32>) -> Self {
        self.score_needed = score_needed;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Badge
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let id = super::next_id();
        let now = super::now();

        cf_query_builder::insert()
            .table("badges")
            .set("name", self.name.unwrap_or_else(|| format!("Badge {id}")))
            .and_then(|q| q.set("slug", self.slug.unwrap_or_else(|| format!("badge-{id}"))))
            .and_then(|q| q.set("badge_type", self.badge_type.unwrap_or(BadgeType::Custom)))
            .and_then(|q| q.set("badge_medal_type", self.medal_type.unwrap_or(BadgeMedalType::Bronze)))
            .and_then(|q| q.set("score_needed", self.score_needed))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build badge fixture")
            .returning("*")
            .into_query_as::<Badge>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert badge fixture")
    }
}

#[derive(Debug)]
pub struct BadgeUserBuilder {
    user_id: Option<i64>,
    badge_id: Option<i64>,
    active: bool,
}

impl Default for BadgeUserBuilder {
    fn default() -> Self {
        Self {
            user_id: None,
            badge_id: None,
            active: true,
        }
    }
}

impl BadgeUserBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn badge(mut self, badge: &Badge) -> Self {
        self.badge_id = Some(badge.badge_id);
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> BadgeUser
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let now = super::now();

        let user_id = match self.user_id {
            Some(uid) => uid,
            None => UserBuilder::new().create(&mut *conn).await.user_id,
        };

        let badge_id = match self.badge_id {
            Some(bid) => bid,
            None => BadgeBuilder::new().create(&mut *conn).await.badge_id,
        };

        cf_query_builder::insert()
            .table("badges_users")
            .set("user_id", user_id)
            .and_then(|q| q.set("badge_id", badge_id))
            .and_then(|q| q.set("active", self.active))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build badge user fixture")
            .returning("*")
            .into_query_as::<BadgeUser>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert badge user fixture")
    }
}

#[derive(Debug, Default)]
pub struct BadgeGroupBuilder {
    name: Option<String>,
    badge_ids: Vec<i64>,
}

impl BadgeGroupBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn badge(mut self, badge: &Badge) -> Self {
        self.badge_ids.push(badge.badge_id);
        self
    }

    pub async fn create<'a, A>(self, db: A) -> BadgeGroupRecord
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let now = super::now();

        let group = cf_query_builder::insert()
            .table("badge_groups")
            .set("name", self.name.unwrap_or_else(|| format!("badge-group-{}", super::next_id())))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build badge group fixture")
            .returning("*")
            .into_query_as::<BadgeGroupRecord>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert badge group fixture");

        for badge_id in self.badge_ids {
            cf_query_builder::insert()
                .table("badges_badge_groups")
                .set("badge_group_id", group.badge_group_id)
                .and_then(|q| q.set("badge_id", badge_id))
                .expect("failed to build badge group badge fixture")
                .into_query()
                .execute(&mut *conn)
                .await
                .expect("failed to insert badge group badge fixture");
        }

        group
    }
}
