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
use cf_core::validations::{self, FieldErrors};
use cf_query_builder::{self as sql, SelectStatement};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgConnection, PgExecutor};

use crate::auditing::{self, Act, Auditable};
use crate::pagination::checked_page_count;

const PATH_TAKEN: &str = "Für diesen Pfad gibt es bereits eine Weiterleitung!";
const MAX_LENGTH: usize = 255;

pub const HTTP_STATUSES: [(i32, &str); 5] = [
    (301, "301 – dauerhaft verschoben"),
    (302, "302 – vorübergehend verschoben"),
    (303, "303 – siehe andere Adresse"),
    (307, "307 – vorübergehend verschoben (Methode bleibt erhalten)"),
    (308, "308 – dauerhaft verschoben (Methode bleibt erhalten)"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct RedirectionRecord {
    pub redirection_id: i64,
    pub path: String,
    pub destination: String,
    pub http_status: i32,
    pub comment: Option<String>,
}

impl Auditable for RedirectionRecord {
    const RELATION: &'static str = "redirections";

    fn audit_id(&self) -> i64 {
        self.redirection_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectionData {
    pub path: String,
    pub destination: String,
    pub http_status: String,
    pub comment: String,
}

impl Default for RedirectionData {
    fn default() -> Self {
        Self {
            path: String::new(),
            destination: String::new(),
            http_status: "301".to_owned(),
            comment: String::new(),
        }
    }
}

impl RedirectionData {
    pub fn from_record(redirection: &RedirectionRecord) -> Self {
        Self {
            path: redirection.path.clone(),
            destination: redirection.destination.clone(),
            http_status: redirection.http_status.to_string(),
            comment: redirection.comment.clone().unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdminRedirectionColumn {
    #[default]
    Path,
    Destination,
    HttpStatus,
}

impl AdminRedirectionColumn {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::Destination => "destination",
            Self::HttpStatus => "http_status",
        }
    }

    fn order_expr(&self) -> &'static str {
        match self {
            Self::Path => "LOWER(path)",
            Self::Destination => "LOWER(destination)",
            Self::HttpStatus => "http_status",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AdminRedirectionPage {
    pub redirections: Vec<RedirectionRecord>,
    pub total: i64,
    pub pages: i64,
}

fn admin_redirections_query(term: Option<&str>) -> Result<SelectStatement, CoreError> {
    let query = sql::select().from("redirections");

    let Some(term) = term else {
        return Ok(query);
    };

    let pattern = format!("%{}%", sql::escape_like(term));

    Ok(query.and_where_with_args(
        "LOWER(path) LIKE LOWER($n) ESCAPE '\\' OR LOWER(destination) LIKE LOWER($n) ESCAPE '\\'",
        vec![pattern.clone(), pattern],
    )?)
}

pub async fn list_admin_redirections(
    term: Option<&str>,
    column: AdminRedirectionColumn,
    descending: bool,
    page: i64,
    per_page: i64,
    db: &mut PgConnection,
) -> Result<Option<AdminRedirectionPage>, CoreError> {
    let total: i64 = admin_redirections_query(term)?
        .select("COUNT(*)")
        .into_query_scalar()
        .fetch_one(&mut *db)
        .await?;

    let Some(pages) = checked_page_count(total, per_page, page) else {
        return Ok(None);
    };

    let direction = if descending { "DESC" } else { "ASC" };

    let redirections = admin_redirections_query(term)?
        .select("redirection_id, path, destination, http_status, comment")
        .order_by(sql::assert_sql_safe(format!("{} {direction}", column.order_expr())))
        .order_by("redirection_id DESC")
        .limit(per_page)
        .offset((page - 1) * per_page)
        .into_query_as()
        .fetch_all(&mut *db)
        .await?;

    Ok(Some(AdminRedirectionPage {
        redirections,
        total,
        pages,
    }))
}

pub async fn get_redirection(
    redirection_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<RedirectionRecord>, CoreError> {
    sqlx::query_as!(RedirectionRecord, "SELECT * FROM redirections WHERE redirection_id = $1", redirection_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

struct ValidRedirection<'a> {
    path: &'a str,
    destination: &'a str,
    http_status: i32,
    comment: Option<&'a str>,
}

async fn path_taken(path: &str, except: Option<i64>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM redirections WHERE path = $1 AND redirection_id IS DISTINCT FROM $2
        ) AS "taken!"
        "#,
        path,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

fn validate_path(errors: &mut FieldErrors, path: &str) {
    if path.is_empty() {
        errors.add("path", "Bitte geben Sie einen Pfad an!");
        return;
    }

    if !path.starts_with('/') || path.starts_with("//") {
        errors.add("path", "Der Pfad muss mit genau einem / beginnen!");
    }

    if path.contains(['?', '#']) {
        errors.add("path", "Der Pfad darf keine Query-Parameter oder Anker enthalten!");
    }

    if path.chars().any(|c| c.is_whitespace() || c.is_control()) {
        errors.add("path", "Der Pfad darf keine Leerzeichen enthalten!");
    }

    validations::max_length(errors, "path", Some(path), MAX_LENGTH, "Der Pfad darf höchstens 255 Zeichen lang sein!");
}

fn validate_destination(errors: &mut FieldErrors, destination: &str, path: &str) {
    if destination.is_empty() {
        errors.add("destination", "Bitte geben Sie ein Ziel an!");
        return;
    }

    if destination.chars().any(|c| c.is_whitespace() || c.is_control()) {
        errors.add("destination", "Das Ziel darf keine Leerzeichen enthalten!");
    } else if destination.starts_with("//") || !destination.starts_with('/') {
        validations::url_format(
            errors,
            "destination",
            Some(destination),
            "Das Ziel muss ein Pfad (beginnend mit /) oder eine http(s)-Adresse sein!",
            "Das Ziel muss ein Pfad (beginnend mit /) oder eine http(s)-Adresse sein!",
        );
    }

    if destination == path {
        errors.add("destination", "Das Ziel darf nicht gleich dem Pfad sein!");
    }

    validations::max_length(
        errors,
        "destination",
        Some(destination),
        MAX_LENGTH,
        "Das Ziel darf höchstens 255 Zeichen lang sein!",
    );
}

async fn validate<'a>(
    data: &'a RedirectionData,
    except: Option<i64>,
    db: &mut PgConnection,
) -> Result<ValidRedirection<'a>, CoreError> {
    let mut errors = FieldErrors::new();
    let path = data.path.trim();
    let destination = data.destination.trim();
    let comment = data.comment.trim();

    validate_path(&mut errors, path);
    validate_destination(&mut errors, destination, path);

    if errors.get("path").is_empty() && path_taken(path, except, &mut *db).await? {
        errors.add("path", PATH_TAKEN);
    }

    let http_status = data
        .http_status
        .trim()
        .parse::<i32>()
        .ok()
        .filter(|status| HTTP_STATUSES.iter().any(|(allowed, _)| allowed == status));

    if http_status.is_none() {
        errors.add("http_status", "Bitte wählen Sie einen gültigen HTTP-Statuscode aus!");
    }

    errors.into_result()?;

    let Some(http_status) = http_status else {
        return Err(CoreError::Validation(FieldErrors::new()));
    };

    Ok(ValidRedirection {
        path,
        destination,
        http_status,
        comment: if comment.is_empty() { None } else { Some(comment) },
    })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let taken = err
        .as_database_error()
        .and_then(|db_err| db_err.constraint())
        .is_some_and(|constraint| constraint == "redirections_path_key");

    if !taken {
        return CoreError::from(err);
    }

    let mut errors = FieldErrors::new();
    errors.add("path", PATH_TAKEN);

    CoreError::Validation(errors)
}

pub async fn create_redirection(
    data: &RedirectionData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<RedirectionRecord, CoreError> {
    let mut tx = db.begin().await?;
    let valid = validate(data, None, &mut tx).await?;

    let redirection = sqlx::query_as!(
        RedirectionRecord,
        r#"
        INSERT INTO redirections (path, destination, http_status, comment)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
        valid.path,
        valid.destination,
        valid.http_status,
        valid.comment
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&redirection, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(redirection)
}

pub async fn update_redirection(
    redirection_id: i64,
    data: &RedirectionData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<RedirectionRecord>, CoreError> {
    let mut tx = db.begin().await?;

    let exists = sqlx::query_scalar!(
        "SELECT redirection_id FROM redirections WHERE redirection_id = $1 FOR UPDATE",
        redirection_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    if exists.is_none() {
        return Ok(None);
    }

    let valid = validate(data, Some(redirection_id), &mut tx).await?;

    let redirection = sqlx::query_as!(
        RedirectionRecord,
        r#"
        UPDATE redirections
        SET path = $1, destination = $2, http_status = $3, comment = $4
        WHERE redirection_id = $5
        RETURNING *
        "#,
        valid.path,
        valid.destination,
        valid.http_status,
        valid.comment,
        redirection_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&redirection, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(redirection))
}

pub async fn delete_redirection(
    redirection_id: i64,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<RedirectionRecord>, CoreError> {
    let mut tx = db.begin().await?;

    let redirection = sqlx::query_as!(
        RedirectionRecord,
        "DELETE FROM redirections WHERE redirection_id = $1 RETURNING *",
        redirection_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(redirection) = redirection else {
        return Ok(None);
    };

    auditing::audit(&redirection, Act::Destroy, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(redirection))
}
