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

use std::sync::atomic::{AtomicU64, Ordering};

use argon2::{Argon2, PasswordHasher};
use cf_domains::accounts::User;
use cf_query_builder::InsertStatement;
use jiff_sqlx::DateTime;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

static NEXT_USERNAME_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub struct UserBuilder {
    username: Option<String>,
    email: Option<String>,
    unconfirmed_email: Option<String>,
    admin: bool,
    active: bool,
    in_deletion: bool,
    protected: bool,
    encrypted_password: Option<String>,
    reset_password_token: Option<String>,
    reset_password_sent_at: Option<DateTime>,
    confirmation_token: Option<String>,
    confirmed_at: Option<DateTime>,
    confirmation_sent_at: Option<DateTime>,
    unconfirmed: bool,

    created_at: Option<DateTime>,
    updated_at: Option<DateTime>,

    avatar_file_name: Option<String>,
    avatar_content_type: Option<String>,
    avatar_file_size: Option<i32>,
    avatar_updated_at: Option<DateTime>,

    score: i32,
    activity: i32,

    confirmation_captcha: Option<String>,
    last_visit: Option<DateTime>,
    inactivity_notification_sent_at: Option<DateTime>,
}

impl Default for UserBuilder {
    fn default() -> Self {
        Self {
            username: None,
            email: None,
            unconfirmed_email: None,
            admin: false,
            active: true,
            in_deletion: false,
            protected: false,
            encrypted_password: None,
            reset_password_token: None,
            reset_password_sent_at: None,
            confirmation_token: None,
            confirmed_at: None,
            confirmation_sent_at: None,
            unconfirmed: false,

            created_at: None,
            updated_at: None,

            avatar_file_name: None,
            avatar_content_type: None,
            avatar_file_size: None,
            avatar_updated_at: None,

            score: 0,
            activity: 0,

            confirmation_captcha: None,
            last_visit: None,
            inactivity_notification_sent_at: None,
        }
    }
}

impl UserBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn username(mut self, username: impl Into<String>) -> Self {
        self.username = Some(username.into());
        self
    }

    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    pub fn unconfirmed_email(mut self, unconfirmed_email: impl Into<String>) -> Self {
        self.unconfirmed_email = Some(unconfirmed_email.into());
        self
    }

    pub fn admin(mut self, admin: bool) -> Self {
        self.admin = admin;
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn in_deletion(mut self, in_deletion: bool) -> Self {
        self.in_deletion = in_deletion;
        self
    }

    pub fn protected(mut self, protected: bool) -> Self {
        self.protected = protected;
        self
    }

    pub fn encrypted_password(mut self, encrypted_password: impl Into<String>) -> Self {
        self.encrypted_password = Some(encrypted_password.into());
        self
    }

    pub fn password(mut self, password: impl AsRef<str>) -> Self {
        let hash = Argon2::default()
            .hash_password(password.as_ref().as_bytes())
            .expect("failed to hash fixture password");

        self.encrypted_password = Some(hash.to_string());
        self
    }

    pub fn reset_password_token(mut self, reset_password_token: impl Into<String>) -> Self {
        self.reset_password_token = Some(reset_password_token.into());
        self
    }

    pub fn reset_password_sent_at(mut self, reset_password_sent_at: impl Into<DateTime>) -> Self {
        self.reset_password_sent_at = Some(reset_password_sent_at.into());
        self
    }

    pub fn confirmation_token(mut self, confirmation_token: impl Into<String>) -> Self {
        self.confirmation_token = Some(confirmation_token.into());
        self
    }

    pub fn confirmed_at(mut self, confirmed_at: impl Into<DateTime>) -> Self {
        self.confirmed_at = Some(confirmed_at.into());
        self
    }

    pub fn confirmation_sent_at(mut self, confirmation_sent_at: impl Into<DateTime>) -> Self {
        self.confirmation_sent_at = Some(confirmation_sent_at.into());
        self
    }

    pub fn unconfirmed(mut self) -> Self {
        self.unconfirmed = true;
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

    pub fn avatar_file_name(mut self, avatar_file_name: impl Into<String>) -> Self {
        self.avatar_file_name = Some(avatar_file_name.into());
        self
    }

    pub fn avatar_content_type(mut self, avatar_content_type: impl Into<String>) -> Self {
        self.avatar_content_type = Some(avatar_content_type.into());
        self
    }

    pub fn avatar_file_size(mut self, avatar_file_size: i32) -> Self {
        self.avatar_file_size = Some(avatar_file_size);
        self
    }

    pub fn avatar_updated_at(mut self, avatar_updated_at: impl Into<DateTime>) -> Self {
        self.avatar_updated_at = Some(avatar_updated_at.into());
        self
    }

    pub fn score(mut self, score: i32) -> Self {
        self.score = score;
        self
    }

    pub fn activity(mut self, activity: i32) -> Self {
        self.activity = activity;
        self
    }

    pub fn confirmation_captcha(mut self, confirmation_captcha: impl Into<String>) -> Self {
        self.confirmation_captcha = Some(confirmation_captcha.into());
        self
    }

    pub fn last_visit(mut self, last_visit: impl Into<DateTime>) -> Self {
        self.last_visit = Some(last_visit.into());
        self
    }

    pub fn inactivity_notification_sent_at(mut self, inactivity_notification_sent_at: impl Into<DateTime>) -> Self {
        self.inactivity_notification_sent_at = Some(inactivity_notification_sent_at.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> User
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        self.into_query()
            .expect("failed to build user fixture")
            .into_query_as::<User>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert user fixture")
    }

    fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let username = self
            .username
            .unwrap_or_else(|| format!("user-{}", NEXT_USERNAME_ID.fetch_add(1, Ordering::Relaxed)));

        let created_at = self.created_at.unwrap_or_else(super::now);
        let updated_at = self.updated_at.unwrap_or(created_at);

        let confirmed_at = if self.unconfirmed {
            None
        } else {
            Some(self.confirmed_at.unwrap_or(created_at))
        };

        let q = cf_query_builder::insert()
            .table("users")
            .set("username", username)?
            .set("email", self.email)?
            .set("unconfirmed_email", self.unconfirmed_email)?
            .set("admin", self.admin)?
            .set("active", self.active)?
            .set("in_deletion", self.in_deletion)?
            .set("protected", self.protected)?
            .set("encrypted_password", self.encrypted_password.unwrap_or_default())?
            .set("reset_password_token", self.reset_password_token)?
            .set("reset_password_sent_at", self.reset_password_sent_at)?
            .set("confirmation_token", self.confirmation_token)?
            .set("confirmed_at", confirmed_at)?
            .set("confirmation_sent_at", self.confirmation_sent_at)?
            .set("created_at", created_at)?
            .set("updated_at", updated_at)?
            .set("avatar_file_name", self.avatar_file_name)?
            .set("avatar_content_type", self.avatar_content_type)?
            .set("avatar_file_size", self.avatar_file_size)?
            .set("avatar_updated_at", self.avatar_updated_at)?
            .set("score", self.score)?
            .set("activity", self.activity)?
            .set("confirmation_captcha", self.confirmation_captcha)?
            .set("last_visit", self.last_visit)?
            .set("inactivity_notification_sent_at", self.inactivity_notification_sent_at)?
            .returning("*");

        Ok(q)
    }
}
