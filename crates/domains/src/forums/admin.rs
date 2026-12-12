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
use cf_core::config::Config;
use cf_core::validations::{self, FieldErrors};
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{DeleteForumJob, Forum, ForumType};
use crate::auditing::{self, Act};
use crate::groups::AccessLevel;
use crate::slug;

pub const RESERVED_SLUGS: &[&str] = &[
    "admin",
    "advent",
    "all",
    "api",
    "archiv",
    "archive",
    "assets",
    "badges",
    "blog",
    "cites",
    "events",
    "feeds",
    "help",
    "images",
    "interesting",
    "invisible",
    "login",
    "logout",
    "m",
    "mails",
    "moderation",
    "my",
    "notifications",
    "offline",
    "passwords",
    "push",
    "register",
    "review",
    "search",
    "share",
    "stats",
    "subscriptions",
    "tags",
    "threads",
    "uploads",
    "users",
    "view-options",
    "watched",
    "ws",
];

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AdminListedForum {
    pub forum_id: i64,
    pub slug: String,
    pub short_name: String,
    pub name: String,
    pub guest_access: AccessLevel,
    pub user_access: AccessLevel,
    pub position: i32,
    pub active: bool,
    pub visible: bool,
    pub r#type: ForumType,
    pub in_deletion: bool,
    pub host: Option<String>,
    pub threads: i64,
    pub messages: i64,
}

pub async fn list_admin_forums(db: impl PgExecutor<'_>) -> Result<Vec<AdminListedForum>, CoreError> {
    sqlx::query_as!(
        AdminListedForum,
        r#"
        SELECT
            f.forum_id,
            f.slug,
            f.short_name,
            f.name,
            f.guest_access AS "guest_access: AccessLevel",
            f.user_access AS "user_access: AccessLevel",
            f.position,
            f.active,
            f.visible,
            f.type AS "type: ForumType",
            f.in_deletion,
            f.host,
            COALESCE(s.threads, 0) AS "threads!",
            COALESCE(s.messages, 0) AS "messages!"
        FROM forums f
        LEFT JOIN (
            SELECT forum_id, SUM(threads)::bigint AS threads, SUM(messages)::bigint AS messages
            FROM forum_stats
            GROUP BY forum_id
        ) s ON s.forum_id = f.forum_id
        ORDER BY f.position, f.forum_id
        "#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_admin_forum(forum_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Forum>, CoreError> {
    sqlx::query_as!(Forum, "SELECT * FROM forums WHERE forum_id = $1", forum_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn forum_counts(forum_id: i64, db: impl PgExecutor<'_>) -> Result<(i64, i64), CoreError> {
    let row = sqlx::query!(
        r#"
        SELECT
            (SELECT COUNT(*) FROM threads WHERE forum_id = $1) AS "threads!",
            (SELECT COUNT(*) FROM messages WHERE forum_id = $1) AS "messages!"
        "#,
        forum_id
    )
    .fetch_one(db)
    .await?;

    Ok((row.threads, row.messages))
}

pub async fn next_position(db: impl PgExecutor<'_>) -> Result<i32, CoreError> {
    sqlx::query_scalar!(r#"SELECT COALESCE(MAX(position), 0) + 1 AS "position!" FROM forums"#)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

#[derive(Debug, Clone, Default)]
pub struct ForumData {
    pub slug: String,
    pub short_name: String,
    pub name: String,
    pub description: String,
    pub keywords: String,
    pub guest_access: String,
    pub user_access: String,
    pub forum_type: String,
    pub host: String,
    pub position: String,
    pub active: bool,
    pub visible: bool,
}

impl ForumData {
    pub fn from_forum(forum: &Forum) -> Self {
        Self {
            slug: forum.slug.clone(),
            short_name: forum.short_name.clone(),
            name: forum.name.clone(),
            description: forum.description.clone().unwrap_or_default(),
            keywords: forum.keywords.clone().unwrap_or_default(),
            guest_access: forum.guest_access.as_str().to_owned(),
            user_access: forum.user_access.as_str().to_owned(),
            forum_type: forum.r#type.as_str().to_owned(),
            host: forum.host.clone().unwrap_or_default(),
            position: forum.position.to_string(),
            active: forum.active,
            visible: forum.visible,
        }
    }
}

struct ValidForum<'a> {
    slug: &'a str,
    short_name: &'a str,
    name: &'a str,
    description: &'a str,
    keywords: Option<&'a str>,
    guest_access: AccessLevel,
    user_access: AccessLevel,
    forum_type: ForumType,
    host: Option<String>,
    position: i32,
}

fn valid_slug_format(slug: &str) -> bool {
    slug::slugify(slug).as_deref() == Some(slug)
}

fn short_link(slug: &str) -> bool {
    slug.strip_prefix('m')
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
}

pub fn reserved_slug(slug: &str) -> bool {
    RESERVED_SLUGS.contains(&slug) || short_link(slug)
}

async fn slug_taken(slug: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM forums WHERE slug = $1 AND forum_id IS DISTINCT FROM $2) AS "taken!""#,
        slug,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

fn valid_host_format(host: &str) -> bool {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };

    let valid_name = name.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });

    let valid_port = port.is_none_or(|port| port.parse::<u16>().is_ok_and(|port| port > 0));

    valid_name && valid_port
}

fn validate_host(errors: &mut FieldErrors, host: &str, forum_type: Option<ForumType>, config: &Config) {
    match forum_type {
        Some(ForumType::Blog) if host.is_empty() => {
            errors.add("host", "Bitte geben Sie für ein Weblog einen Host an!");
        }

        Some(ForumType::Forum) if !host.is_empty() => {
            errors.add("host", "Ein Host kann nur für Weblogs angegeben werden!");
        }

        _ => {}
    }

    if host.is_empty() {
        return;
    }

    validations::max_length(errors, "host", Some(host), 255, "Der Host darf höchstens 255 Zeichen lang sein!");

    if !valid_host_format(host) {
        errors.add("host", "Bitte geben Sie einen gültigen Host ohne Schema und Pfad an (z. B. blog.example.org)!");
    }

    if config.host().eq_ignore_ascii_case(host) {
        errors.add("host", "Der Host darf nicht der Host des Forums sein!");
    }
}

async fn host_taken(host: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM forums WHERE lower(host) = $1 AND forum_id IS DISTINCT FROM $2) AS "taken!""#,
        host,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn has_threads(forum_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(r#"SELECT EXISTS(SELECT 1 FROM threads WHERE forum_id = $1) AS "exists!""#, forum_id)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

fn validate_slug(errors: &mut FieldErrors, slug: &str) {
    validations::required(errors, "slug", Some(slug), "Bitte geben Sie einen Slug an!");

    if slug.is_empty() {
        return;
    }

    if !valid_slug_format(slug) {
        errors.add("slug", "Der Slug darf nur aus Kleinbuchstaben, Ziffern und einzelnen Bindestrichen bestehen!");
    }

    validations::min_length(errors, "slug", Some(slug), 2, "Der Slug muss mindestens 2 Zeichen lang sein!");
    validations::max_length(errors, "slug", Some(slug), 50, "Der Slug darf höchstens 50 Zeichen lang sein!");

    if reserved_slug(slug) {
        errors.add("slug", "Dieser Slug ist reserviert!");
    }
}

async fn validate<'a>(
    data: &'a ForumData,
    existing: Option<&Forum>,
    config: &Config,
    db: &mut PgConnection,
) -> Result<ValidForum<'a>, CoreError> {
    let mut errors = FieldErrors::new();

    let slug = data.slug.trim();
    let short_name = data.short_name.trim();
    let name = data.name.trim();
    let description = data.description.trim();
    let keywords = data.keywords.trim();

    validations::required(&mut errors, "name", Some(name), "Bitte geben Sie einen Namen an!");
    validations::max_length(&mut errors, "name", Some(name), 255, "Der Name darf höchstens 255 Zeichen lang sein!");

    validations::required(&mut errors, "short_name", Some(short_name), "Bitte geben Sie einen Kurznamen an!");
    validations::max_length(
        &mut errors,
        "short_name",
        Some(short_name),
        255,
        "Der Kurzname darf höchstens 255 Zeichen lang sein!",
    );

    validations::required(&mut errors, "description", Some(description), "Bitte geben Sie eine Beschreibung an!");
    validations::max_length(
        &mut errors,
        "keywords",
        Some(keywords),
        255,
        "Die Schlüsselwörter dürfen höchstens 255 Zeichen lang sein!",
    );

    let changed = existing.is_none_or(|forum| forum.slug != slug);

    if changed {
        match existing {
            Some(forum) if has_threads(forum.forum_id, &mut *db).await? => {
                errors.add("slug", "Der Slug kann nicht geändert werden, solange das Forum Threads enthält!");
            }

            _ => {
                validate_slug(&mut errors, slug);

                if !slug.is_empty() && slug_taken(slug, existing.map(|forum| forum.forum_id), &mut *db).await? {
                    errors.add("slug", "Der Slug ist bereits vergeben!");
                }
            }
        }
    }

    let guest_access = AccessLevel::forum_from_str(data.guest_access.trim());

    if guest_access.is_none() {
        errors.add("guest_access", "Bitte wählen Sie ein gültiges Recht für Gäste aus!");
    }

    let user_access = AccessLevel::forum_from_str(data.user_access.trim());

    if user_access.is_none() {
        errors.add("user_access", "Bitte wählen Sie ein gültiges Recht für angemeldete Benutzer aus!");
    }

    if let (Some(guest), Some(user)) = (guest_access, user_access)
        && user < guest
    {
        errors.add("user_access", "Angemeldete Benutzer dürfen nicht weniger Rechte haben als Gäste!");
    }

    let forum_type = ForumType::parse(data.forum_type.trim());

    if forum_type.is_none() {
        errors.add("forum_type", "Bitte wählen Sie eine gültige Art aus!");
    }

    let host = data.host.trim().to_ascii_lowercase();
    validate_host(&mut errors, &host, forum_type, config);

    if !host.is_empty() && host_taken(&host, existing.map(|forum| forum.forum_id), &mut *db).await? {
        errors.add("host", "Der Host ist bereits vergeben!");
    }

    let position = data.position.trim().parse::<i32>().ok();

    if position.is_none() {
        errors.add("position", "Bitte geben Sie eine ganze Zahl als Position an!");
    }

    if !errors.is_empty() {
        return Err(CoreError::Validation(errors));
    }

    let (Some(guest_access), Some(user_access), Some(forum_type), Some(position)) =
        (guest_access, user_access, forum_type, position)
    else {
        return Err(CoreError::Validation(errors));
    };

    Ok(ValidForum {
        slug,
        short_name,
        name,
        description,
        keywords: if keywords.is_empty() { None } else { Some(keywords) },
        guest_access,
        user_access,
        forum_type,
        host: if host.is_empty() { None } else { Some(host) },
        position,
    })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let constraint = err.as_database_error().and_then(|db_err| db_err.constraint());

    let (field, message) = match constraint {
        Some("forums_slug_idx") => ("slug", "Der Slug ist bereits vergeben!"),
        Some("forums_host_idx") => ("host", "Der Host ist bereits vergeben!"),
        _ => return CoreError::from(err),
    };

    let mut errors = FieldErrors::new();
    errors.add(field, message);

    CoreError::Validation(errors)
}

pub async fn create_forum(
    data: &ForumData,
    actor_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<Forum, CoreError> {
    let mut tx = db.begin().await?;
    let valid = validate(data, None, config, &mut tx).await?;

    let forum = sqlx::query_as!(
        Forum,
        r#"
        INSERT INTO forums
            (slug, short_name, name, description, keywords, guest_access, user_access, type, host, position,
             active, visible, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, NOW() AT TIME ZONE 'utc', NOW() AT TIME ZONE 'utc')
        RETURNING *
        "#,
        valid.slug,
        valid.short_name,
        valid.name,
        valid.description,
        valid.keywords,
        valid.guest_access as AccessLevel,
        valid.user_access as AccessLevel,
        valid.forum_type as ForumType,
        valid.host,
        valid.position,
        data.active,
        data.visible
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&forum, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(forum)
}

pub async fn update_forum(
    forum_id: i64,
    data: &ForumData,
    actor_id: i64,
    config: &Config,
    db: &mut PgConnection,
) -> Result<Option<Forum>, CoreError> {
    let mut tx = db.begin().await?;

    let existing =
        sqlx::query_as!(Forum, "SELECT * FROM forums WHERE forum_id = $1 AND NOT in_deletion FOR UPDATE", forum_id)
            .fetch_optional(&mut *tx)
            .await?;

    let Some(existing) = existing else {
        return Ok(None);
    };

    let valid = validate(data, Some(&existing), config, &mut tx).await?;

    let forum = sqlx::query_as!(
        Forum,
        r#"
        UPDATE forums
        SET
            slug = $1,
            short_name = $2,
            name = $3,
            description = $4,
            keywords = $5,
            guest_access = $6,
            user_access = $7,
            type = $8,
            host = $9,
            position = $10,
            active = $11,
            visible = $12,
            updated_at = NOW() AT TIME ZONE 'utc'
        WHERE forum_id = $13
        RETURNING *
        "#,
        valid.slug,
        valid.short_name,
        valid.name,
        valid.description,
        valid.keywords,
        valid.guest_access as AccessLevel,
        valid.user_access as AccessLevel,
        valid.forum_type as ForumType,
        valid.host,
        valid.position,
        data.active,
        data.visible,
        forum_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&forum, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(forum))
}

pub async fn start_forum_deletion(
    forum_id: i64,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<Forum>, CoreError> {
    let mut tx = db.begin().await?;

    let forum = sqlx::query_as!(
        Forum,
        r#"
        UPDATE forums
        SET in_deletion = true, active = false, visible = false, updated_at = NOW() AT TIME ZONE 'utc'
        WHERE forum_id = $1 AND NOT in_deletion
        RETURNING *
        "#,
        forum_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(forum) = forum else {
        return Ok(None);
    };

    auditing::audit(&forum, Act::Destroy, Some(actor_id), &mut tx).await?;
    cf_jobs::enqueue(DeleteForumJob { forum_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(forum))
}
