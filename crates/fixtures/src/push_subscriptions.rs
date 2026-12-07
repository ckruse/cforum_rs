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
use cf_domains::push::PushSubscription;
use cf_query_builder::InsertStatement;
use jiff_sqlx::DateTime;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

use crate::UserBuilder;

pub const TEST_P256DH: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
pub const TEST_AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

#[derive(Debug, Default)]
pub struct PushSubscriptionBuilder {
    user_id: Option<i64>,
    endpoint: Option<String>,
    user_agent: Option<String>,
    last_used_at: Option<DateTime>,
    deactivated_at: Option<DateTime>,
}

impl PushSubscriptionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn user(mut self, user: &User) -> Self {
        self.user_id = Some(user.user_id);
        self
    }

    pub fn endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = Some(endpoint.into());
        self
    }

    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = Some(user_agent.into());
        self
    }

    pub fn last_used_at(mut self, last_used_at: impl Into<DateTime>) -> Self {
        self.last_used_at = Some(last_used_at.into());
        self
    }

    pub fn deactivated_at(mut self, deactivated_at: impl Into<DateTime>) -> Self {
        self.deactivated_at = Some(deactivated_at.into());
        self
    }

    pub async fn create<'a, A>(mut self, db: A) -> PushSubscription
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        if self.user_id.is_none() {
            self.user_id = Some(UserBuilder::new().create(&mut *conn).await.user_id);
        }

        self.into_query()
            .expect("failed to build push subscription fixture")
            .into_query_as::<PushSubscription>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert push subscription fixture")
    }

    fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let id = super::next_id();

        let q = cf_query_builder::insert()
            .table("push_subscriptions")
            .set("user_id", self.user_id.expect("push subscription fixture needs a user"))?
            .set(
                "endpoint",
                self.endpoint
                    .unwrap_or_else(|| format!("https://fcm.googleapis.com/fcm/send/{id}")),
            )?
            .set("p256dh", TEST_P256DH)?
            .set("auth", TEST_AUTH)?
            .set("user_agent", self.user_agent)?
            .set("last_used_at", self.last_used_at)?
            .set("deactivated_at", self.deactivated_at)?
            .returning("*");

        Ok(q)
    }
}
