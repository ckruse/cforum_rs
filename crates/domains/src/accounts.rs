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

use std::fmt::Debug;
use std::sync::Arc;

use async_trait::async_trait;
use cf_core::CoreError;
use jiff::SignedDuration;
use jiff_sqlx::DateTime;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgExecutor, PgPool};

mod activity;
mod admin_users;
mod authentication;
mod authors;
mod avatar;
mod deletion;
mod inactivity;
mod mailers;
mod mastodon;
mod mentions;
mod passwords;
mod profile;
mod registrations;
mod remember;

pub use activity::*;
pub use admin_users::*;
pub use authentication::*;
pub use authors::*;
pub use avatar::*;
pub use deletion::*;
pub use inactivity::*;
pub use mailers::*;
pub use mastodon::*;
pub use mentions::*;
pub use passwords::*;
pub use profile::*;
pub use registrations::*;
pub use remember::*;

use crate::abilities;
use crate::auditing::Auditable;
use crate::badges::{Badge, BadgeType};
use crate::forums::Forum;
use crate::groups::{self, AccessLevel, Permission};
use crate::settings::{self, Options};

pub const LAST_VISIT_UPDATE_INTERVAL: SignedDuration = SignedDuration::from_mins(10);

// DO NOT DERIVE DEBUG! encrypted_password and the tokens should never be in the logs
#[derive(Clone, sqlx::FromRow)]
pub struct User {
    pub user_id: i64,
    pub username: String,
    pub email: Option<String>,
    pub unconfirmed_email: Option<String>,
    pub admin: bool,
    pub active: bool,
    pub in_deletion: bool,
    pub encrypted_password: String,
    pub reset_password_token: Option<String>,
    pub reset_password_sent_at: Option<DateTime>,
    pub confirmation_token: Option<String>,
    pub confirmed_at: Option<DateTime>,
    pub confirmation_sent_at: Option<DateTime>,
    pub email_change_sent_at: Option<DateTime>,

    pub created_at: DateTime,
    pub updated_at: DateTime,

    pub avatar_file_name: Option<String>,
    pub avatar_content_type: Option<String>,
    pub avatar_file_size: Option<i32>,
    pub avatar_updated_at: Option<DateTime>,

    pub score: i32,
    pub activity: i32,
    pub session_version: i32,

    pub confirmation_captcha: Option<String>,
    pub last_visit: Option<DateTime>,
    pub inactivity_notification_sent_at: Option<DateTime>,
}

impl Auditable for User {
    const RELATION: &'static str = "users";

    fn audit_id(&self) -> i64 {
        self.user_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let badges = sqlx::query_as!(
            Badge,
            r#"
            SELECT b.*
            FROM badges b
            JOIN badges_users bu USING (badge_id)
            WHERE bu.user_id = $1
            ORDER BY b.badge_id
            "#,
            self.user_id
        )
        .fetch_all(&mut *db)
        .await?;

        Ok(json!({
            "user_id": self.user_id,
            "username": self.username,
            "admin": self.admin,
            "active": self.active,
            "in_deletion": self.in_deletion,
            "confirmed_at": self.confirmed_at,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "avatar_file_name": self.avatar_file_name,
            "avatar_content_type": self.avatar_content_type,
            "avatar_file_size": self.avatar_file_size,
            "avatar_updated_at": self.avatar_updated_at,
            "score": self.score,
            "activity": self.activity,
            "last_visit": self.last_visit,
            "inactivity_notification_sent_at": self.inactivity_notification_sent_at,
            "badges": badges,
        }))
    }
}

impl Debug for User {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("User")
            .field("user_id", &self.user_id)
            .field("username", &self.username)
            .field("email", &self.email)
            .field("unconfirmed_email", &self.unconfirmed_email)
            .field("admin", &self.admin)
            .field("active", &self.active)
            .field("in_deletion", &self.in_deletion)
            .field("reset_password_sent_at", &self.reset_password_sent_at)
            .field("confirmed_at", &self.confirmed_at)
            .field("confirmation_sent_at", &self.confirmation_sent_at)
            .field("email_change_sent_at", &self.email_change_sent_at)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("avatar_file_name", &self.avatar_file_name)
            .field("avatar_content_type", &self.avatar_content_type)
            .field("avatar_file_size", &self.avatar_file_size)
            .field("avatar_updated_at", &self.avatar_updated_at)
            .field("score", &self.score)
            .field("activity", &self.activity)
            .field("session_version", &self.session_version)
            .field("last_visit", &self.last_visit)
            .field("inactivity_notification_sent_at", &self.inactivity_notification_sent_at)
            .finish()
    }
}

impl User {
    pub fn is_confirmed(&self) -> bool {
        self.confirmed_at.is_some()
    }

    pub fn is_active(&self) -> bool {
        self.active && !self.in_deletion
    }

    pub fn has_password(&self) -> bool {
        !self.encrypted_password.is_empty()
    }
}

impl HasAvatar for User {
    fn user_id(&self) -> i64 {
        self.user_id
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionUser {
    pub user_id: i64,
    pub username: String,
    pub email: Option<String>,
    pub admin: bool,
    pub active: bool,

    pub created_at: DateTime,
    pub updated_at: DateTime,

    pub avatar_file_name: Option<String>,
    pub avatar_content_type: Option<String>,
    pub avatar_file_size: Option<i32>,
    pub avatar_updated_at: Option<DateTime>,

    pub score: i32,
    pub activity: i32,

    pub last_visit: Option<DateTime>,

    pub session_version: i32,
    pub unconfirmed: bool,

    pub badges: Vec<BadgeType>,

    #[sqlx(skip)]
    pub global_moderator: bool,

    #[sqlx(skip)]
    pub permissions: Vec<Permission>,

    #[sqlx(skip)]
    pub settings: Option<Options>,
}

impl SessionUser {
    pub fn has_badge(&self, badge: BadgeType) -> bool {
        self.badges.contains(&badge)
    }

    pub fn moderates_any_forum(&self, forums: &[Arc<Forum>]) -> bool {
        self.admin
            || forums
                .iter()
                .any(|forum| abilities::session_access_forum(Some(self), forum, AccessLevel::Moderate))
    }
}

impl HasAvatar for SessionUser {
    fn user_id(&self) -> i64 {
        self.user_id
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}

#[async_trait]
pub trait SessionUserTrait {
    fn is_admin(&self) -> bool;
    async fn is_global_moderator(&self, db: &mut PgConnection) -> Result<bool, CoreError>;
    async fn permissions(&self, db: &mut PgConnection) -> Result<Vec<Permission>, CoreError>;
}

#[async_trait]
impl SessionUserTrait for User {
    fn is_admin(&self) -> bool {
        self.admin
    }

    async fn is_global_moderator(&self, db: &mut PgConnection) -> Result<bool, CoreError> {
        sqlx::query_scalar!(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM badges_users bu
                JOIN badges b USING(badge_id)
                WHERE bu.user_id = $1 AND bu.active AND b.badge_type = 'moderator_tools'
            ) AS "moderator!"
            "#,
            self.user_id
        )
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
    }

    async fn permissions(&self, db: &mut PgConnection) -> Result<Vec<Permission>, CoreError> {
        groups::permissions_for_user(self.user_id, db).await
    }
}

#[async_trait]
impl SessionUserTrait for SessionUser {
    fn is_admin(&self) -> bool {
        self.admin
    }

    async fn is_global_moderator(&self, _db: &mut PgConnection) -> Result<bool, CoreError> {
        Ok(self.global_moderator)
    }

    async fn permissions(&self, _db: &mut PgConnection) -> Result<Vec<Permission>, CoreError> {
        Ok(self.permissions.clone())
    }
}

pub async fn get_user_by_email(email: &str, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(
        User,
        r#"
        SELECT * FROM users
        WHERE
            LOWER(email) = LOWER($1)
            AND active = true
            AND NOT in_deletion
        "#,
        email
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_session_user(user_id: i64, db: &PgPool) -> Result<Option<SessionUser>, CoreError> {
    let user: Option<SessionUser> = sqlx::query_as(
        r#"
            SELECT
                *,
                ARRAY(
                    SELECT b.badge_type
                    FROM badges_users bu
                    JOIN badges b USING(badge_id)
                    WHERE bu.user_id = u.user_id AND bu.active
                ) AS "badges",
                (confirmed_at IS NULL) AS "unconfirmed"
            FROM users u
            WHERE
                user_id = $1
                AND active = true
                AND NOT in_deletion
            "#,
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;

    let Some(mut user) = user else {
        return Ok(None);
    };

    user.global_moderator = user.has_badge(BadgeType::ModeratorTools);
    user.permissions = groups::permissions_for_user(user.user_id, db).await?;
    user.settings = settings::load_user_settings(user.user_id, db)
        .await?
        .map(|s| s.options.0.user_settings());

    Ok(Some(user))
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn generate_token() -> (String, String) {
    let bytes: [u8; 32] = rand::random();
    let token = to_hex(&bytes);
    let hash = hash_token(&token);

    (token, hash)
}

pub fn hash_token(token: &str) -> String {
    to_hex(&Sha256::digest(token.as_bytes()))
}

pub async fn get_active_user(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(User, "SELECT * FROM users WHERE user_id = $1 AND active AND NOT in_deletion", user_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn list_active_admins(db: impl PgExecutor<'_>) -> Result<Vec<User>, CoreError> {
    sqlx::query_as!(User, "SELECT * FROM users WHERE admin AND active AND NOT in_deletion ORDER BY user_id")
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn get_active_user_by_username(username: &str, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(
        User,
        "SELECT * FROM users WHERE LOWER(username) = LOWER($1) AND active AND NOT in_deletion",
        username
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

#[derive(Debug, Clone)]
pub struct Moderator {
    pub user_id: i64,
    pub username: String,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
}

impl HasAvatar for Moderator {
    fn user_id(&self) -> i64 {
        self.user_id
    }

    fn avatar_file_name(&self) -> Option<&str> {
        self.avatar_file_name.as_deref()
    }

    fn avatar_updated_at(&self) -> Option<&DateTime> {
        self.avatar_updated_at.as_ref()
    }
}

pub async fn list_moderators(db: impl PgExecutor<'_>) -> Result<Vec<Moderator>, CoreError> {
    sqlx::query_as!(
        Moderator,
        r#"SELECT u.user_id, u.username, u.avatar_file_name, u.avatar_updated_at
             FROM users u
            WHERE u.active AND NOT u.in_deletion
              AND (u.admin
                   OR u.user_id IN (SELECT gu.user_id
                                      FROM groups_users gu
                                      JOIN forums_groups_permissions p USING (group_id)
                                     WHERE p.permission = 'moderate')
                   OR u.user_id IN (SELECT bu.user_id
                                      FROM badges_users bu
                                      JOIN badges b USING (badge_id)
                                     WHERE b.badge_type = 'moderator_tools' AND bu.active))
            ORDER BY lower(u.username), u.user_id"#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn reset_last_visit(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<DateTime>, CoreError> {
    sqlx::query_scalar!(
        r#"
        UPDATE users SET last_visit = NOW() AT TIME ZONE 'utc', inactivity_notification_sent_at = NULL
        WHERE
            user_id = $1
            AND (last_visit IS NULL OR last_visit < NOW() AT TIME ZONE 'utc' - make_interval(secs => $2))
        RETURNING last_visit AS "last_visit!"
        "#,
        user_id,
        LAST_VISIT_UPDATE_INTERVAL.as_secs_f64()
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}
