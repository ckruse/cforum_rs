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

use cf_core::CoreError;
use cf_core::text::normalize_name;
use cf_core::validations::FieldErrors;
use cf_query_builder::{self as sql, SelectStatement};
use jiff_sqlx::DateTime;
use serde::Deserialize;
use sqlx::{PgConnection, PgExecutor, PgPool};

use super::{HasAvatar, User, authentication, delete_all_tokens, validate_email, validate_password, validate_username};
use crate::auditing::{self, Act};
use crate::effects::Effects;
use crate::live::Affected;
use crate::page_cache::Site;
use crate::pagination::checked_page_count;
use crate::profiles::PUBLIC_AFTER_DAYS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdminColumn {
    #[default]
    Username,
    Email,
    Score,
    Activity,
    CreatedAt,
    ConfirmedAt,
    Active,
    LastVisit,
}

impl AdminColumn {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Email => "email",
            Self::Score => "score",
            Self::Activity => "activity",
            Self::CreatedAt => "created_at",
            Self::ConfirmedAt => "confirmed_at",
            Self::Active => "active",
            Self::LastVisit => "last_visit",
        }
    }

    fn order_expr(&self) -> &'static str {
        match self {
            Self::Username => "LOWER(username)",
            Self::Email => "LOWER(email)",
            other => other.as_str(),
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AdminListedUser {
    pub user_id: i64,
    pub username: String,
    pub email: Option<String>,
    pub admin: bool,
    pub active: bool,
    pub protected: bool,
    pub score: i32,
    pub activity: i32,
    pub created_at: DateTime,
    pub confirmed_at: Option<DateTime>,
    pub last_visit: Option<DateTime>,
    pub avatar_file_name: Option<String>,
    pub avatar_updated_at: Option<DateTime>,
}

impl HasAvatar for AdminListedUser {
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

#[derive(Debug, Clone)]
pub struct AdminUserPage {
    pub users: Vec<AdminListedUser>,
    pub total: i64,
    pub pages: i64,
}

fn admin_users_query(term: Option<&str>) -> Result<SelectStatement, CoreError> {
    let query = sql::select().from("users").and_where("NOT in_deletion");

    let Some(term) = term else {
        return Ok(query);
    };

    let pattern = format!("%{}%", sql::escape_like(term));

    Ok(query.and_where_with_args(
        "LOWER(username) LIKE LOWER($n) ESCAPE '\\' OR LOWER(email) LIKE LOWER($n) ESCAPE '\\'",
        vec![pattern.clone(), pattern],
    )?)
}

pub async fn list_admin_users(
    term: Option<&str>,
    column: AdminColumn,
    descending: bool,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<AdminUserPage>, CoreError> {
    let total: i64 = admin_users_query(term)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let direction = if descending {
        "DESC NULLS LAST"
    } else {
        "ASC NULLS FIRST"
    };

    let users = admin_users_query(term)?
        .select(
            "user_id, username, email, admin, active, protected, score, activity, created_at, confirmed_at, \
             last_visit, avatar_file_name, avatar_updated_at",
        )
        .order_by(sql::assert_sql_safe(format!("{} {direction}", column.order_expr())))
        .order_by("user_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(AdminUserPage { users, total, pages }))
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct NewProfile {
    pub user_id: i64,
    pub username: String,
    pub created_at: DateTime,
    pub url: Option<String>,
    pub description: Option<String>,
    pub jabber_id: Option<String>,
    pub twitter_handle: Option<String>,
    pub mastodon: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewProfilePage {
    pub profiles: Vec<NewProfile>,
    pub total: i64,
    pub pages: i64,
}

fn new_profiles_query() -> Result<SelectStatement, CoreError> {
    Ok(sql::select()
        .from("users u")
        .inner_join("settings s", "s.user_id = u.user_id AND s.forum_id IS NULL")
        .and_where("u.active AND NOT u.in_deletion")
        .and_where(
            r#"
            COALESCE(s.options->>'url', '') <> ''
            OR COALESCE(s.options->>'description', '') <> ''
            OR COALESCE(s.options->>'jabber_id', '') <> ''
            OR COALESCE(s.options->>'twitter_handle', '') <> ''
            OR COALESCE(s.options->>'mastodon', '') <> ''
            "#,
        )
        .and_where_with_args(
            r#"
            NOT EXISTS (
                SELECT 1
                FROM messages m
                WHERE
                    m.user_id = u.user_id
                    AND NOT m.deleted
                    AND NOT m.draft
                    AND m.created_at <= (now() AT TIME ZONE 'UTC') - ($n::bigint * interval '1 day')
            )
            "#,
            vec![PUBLIC_AFTER_DAYS],
        )?)
}

pub async fn count_new_profiles(db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    Ok(new_profiles_query()?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(db)
        .await?)
}

pub async fn list_new_profiles(
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<NewProfilePage>, CoreError> {
    let total = count_new_profiles(&mut *db).await?;
    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let profiles = new_profiles_query()?
        .select(
            r#"
            u.user_id,
            u.username,
            u.created_at,
            s.options->>'url' AS url,
            s.options->>'description' AS description,
            s.options->>'jabber_id' AS jabber_id,
            s.options->>'twitter_handle' AS twitter_handle,
            s.options->>'mastodon' AS mastodon
            "#,
        )
        .order_by("u.created_at DESC")
        .order_by("u.user_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(NewProfilePage { profiles, total, pages }))
}

pub async fn get_admin_user(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<User>, CoreError> {
    sqlx::query_as!(User, "SELECT * FROM users WHERE user_id = $1 AND NOT in_deletion", user_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

#[derive(Debug, Clone)]
pub struct AdminUserData {
    pub username: String,
    pub email: String,
    pub admin: bool,
    pub active: bool,
    pub protected: bool,
    pub password: String,
    pub password_confirmation: String,
}

impl AdminUserData {
    fn changes_password(&self) -> bool {
        !self.password.is_empty() || !self.password_confirmation.is_empty()
    }
}

async fn email_taken(email: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
          SELECT user_id
          FROM users
          WHERE LOWER(email) = LOWER($1) AND user_id IS DISTINCT FROM $2
        ) AS "result!"
        "#,
        email,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn validate_admin_user(
    data: &AdminUserData,
    current: Option<&User>,
    nick_denylist: &[String],
    db: &mut PgConnection,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    validate_username(&mut errors, &data.username, nick_denylist, current, &mut *db).await?;
    validate_email(&mut errors, "email", data.email.trim());

    if email_taken(data.email.trim(), current.map(|user| user.user_id), &mut *db).await? {
        errors.add("email", "Die E-Mail-Adresse ist bereits vergeben!");
    }

    if current.is_none() || data.changes_password() {
        validate_password(&mut errors, &data.password, &data.password_confirmation);
    }

    Ok(errors)
}

fn unique_violation(err: &sqlx::Error) -> Option<CoreError> {
    let sqlx::Error::Database(db_err) = err else {
        return None;
    };

    let (field, message) = match db_err.constraint() {
        Some("users_username_idx") => ("username", "Der Benutzername ist bereits vergeben!"),
        Some("users_email_idx") => ("email", "Die E-Mail-Adresse ist bereits vergeben!"),
        _ => return None,
    };

    let mut errors = FieldErrors::new();
    errors.add(field, message);

    Some(CoreError::Validation(errors))
}

pub async fn create_admin_user(
    data: &AdminUserData,
    nick_denylist: &[String],
    actor_id: Option<i64>,
    db: &PgPool,
) -> Result<User, CoreError> {
    validate_admin_user(data, None, nick_denylist, &mut *db.acquire().await?)
        .await?
        .into_result()?;

    let password = authentication::hash_password(&data.password).await?;
    let mut tx = db.begin().await?;

    let result = sqlx::query_as!(
        User,
        r#"
        INSERT INTO users
            (username, email, encrypted_password, admin, active, protected, confirmed_at, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        normalize_name(&data.username),
        data.email.trim(),
        password,
        data.admin,
        data.active,
        data.protected
    )
    .fetch_one(&mut *tx)
    .await;

    let user = match result {
        Ok(user) => user,
        Err(err) => return Err(unique_violation(&err).unwrap_or_else(|| err.into())),
    };

    auditing::audit(&user, Act::Create, actor_id, &mut tx).await?;

    tx.commit().await?;

    Ok(user)
}

pub async fn update_admin_user(
    user: &User,
    data: &AdminUserData,
    own: bool,
    nick_denylist: &[String],
    actor_id: i64,
    db: &PgPool,
) -> Result<(User, Effects), CoreError> {
    validate_admin_user(data, Some(user), nick_denylist, &mut *db.acquire().await?)
        .await?
        .into_result()?;

    let (admin, active) = if own {
        (user.admin, user.active)
    } else {
        (data.admin, data.active)
    };

    let password = if data.changes_password() {
        Some(authentication::hash_password(&data.password).await?)
    } else {
        None
    };

    let lost_access = password.is_some() || (user.admin && !admin) || (user.active && !active);
    let mut tx = db.begin().await?;

    let result = sqlx::query_as!(
        User,
        r#"
        UPDATE users
        SET
            username = $1,
            email = $2,
            unconfirmed_email = NULL,
            email_change_sent_at = NULL,
            admin = $3,
            active = $4,
            protected = $8,
            inactivity_notification_sent_at = CASE WHEN $8 THEN NULL ELSE inactivity_notification_sent_at END,
            encrypted_password = COALESCE($5, encrypted_password),
            reset_password_token = CASE WHEN $5::text IS NULL THEN reset_password_token ELSE NULL END,
            reset_password_sent_at = CASE WHEN $5::text IS NULL THEN reset_password_sent_at ELSE NULL END,
            session_version = CASE WHEN $6 THEN session_version + 1 ELSE session_version END,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE user_id = $7
        RETURNING *
        "#,
        normalize_name(&data.username),
        data.email.trim(),
        admin,
        active,
        password,
        lost_access,
        user.user_id,
        data.protected
    )
    .fetch_one(&mut *tx)
    .await;

    let updated = match result {
        Ok(updated) => updated,
        Err(err) => return Err(unique_violation(&err).unwrap_or_else(|| err.into())),
    };

    if lost_access {
        delete_all_tokens(user.user_id, &mut *tx).await?;
    }

    auditing::audit(&updated, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    let mut effects = Effects::new().access_changed(Affected::Users(vec![user.user_id]));

    if updated.username != user.username {
        effects = effects.all_pages();
    } else if updated.admin != user.admin || updated.active != user.active {
        effects = effects.page(Site::Forum, "/help");
    }

    Ok((updated, effects))
}
