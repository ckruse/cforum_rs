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
use cf_jobs::EnqueueOpts;
use sqlx::{Connection, PgConnection, PgExecutor};

use super::{SearchSection, SectionType};
use crate::auditing::{self, Act};
use crate::search::DeleteSearchSectionJob;

const NAME_TAKEN: &str = "Es gibt bereits einen Suchbereich mit diesem Namen!";
const FORUM_TAKEN: &str = "Für dieses Forum gibt es bereits einen Suchbereich!";
const CITES_TAKEN: &str = "Es gibt bereits einen Suchbereich für Zitate!";

#[derive(Debug, Clone)]
pub struct AdminListedSection {
    pub search_section_id: i32,
    pub name: String,
    pub position: i32,
    pub active_by_default: bool,
    pub forum_id: Option<i64>,
    pub section_type: SectionType,
    pub in_deletion: bool,
    pub forum_name: Option<String>,
    pub documents: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionData {
    pub name: String,
    pub position: String,
    pub section_type: String,
    pub forum_id: String,
    pub active_by_default: bool,
}

impl SectionData {
    pub fn from_section(section: &SearchSection) -> Self {
        Self {
            name: section.name.clone(),
            position: section.position.to_string(),
            section_type: section.section_type.as_str().to_owned(),
            forum_id: section.forum_id.map(|id| id.to_string()).unwrap_or_default(),
            active_by_default: section.active_by_default,
        }
    }
}

pub async fn list_admin_sections(db: impl PgExecutor<'_>) -> Result<Vec<AdminListedSection>, CoreError> {
    sqlx::query_as!(
        AdminListedSection,
        r#"
        SELECT
            s.search_section_id,
            s.name,
            s.position,
            s.active_by_default,
            s.forum_id,
            s.section_type AS "section_type: SectionType",
            s.in_deletion,
            f.name AS "forum_name?",
            (SELECT COUNT(*) FROM search_documents d WHERE d.search_section_id = s.search_section_id) AS "documents!"
        FROM search_sections s
        LEFT JOIN forums f USING (forum_id)
        ORDER BY s.position, s.search_section_id
        "#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_section(search_section_id: i32, db: impl PgExecutor<'_>) -> Result<Option<SearchSection>, CoreError> {
    sqlx::query_as!(SearchSection, "SELECT * FROM search_sections WHERE search_section_id = $1", search_section_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn section_document_count(search_section_id: i32, db: impl PgExecutor<'_>) -> Result<i64, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "documents!" FROM search_documents WHERE search_section_id = $1"#,
        search_section_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn next_position(db: impl PgExecutor<'_>) -> Result<i32, CoreError> {
    sqlx::query_scalar!(r#"SELECT COALESCE(MAX(position), 0) + 1 AS "position!" FROM search_sections"#)
        .fetch_one(db)
        .await
        .map_err(CoreError::from)
}

struct ValidSection<'a> {
    name: &'a str,
    position: i32,
    section_type: SectionType,
    forum_id: Option<i64>,
    active_by_default: bool,
}

async fn name_taken(name: &str, except: Option<i32>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM search_sections
            WHERE NOT in_deletion AND LOWER(name) = LOWER($1) AND search_section_id IS DISTINCT FROM $2
        ) AS "taken!"
        "#,
        name,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn forum_available(forum_id: i64, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM forums WHERE forum_id = $1 AND NOT in_deletion) AS "available!""#,
        forum_id
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn forum_taken(forum_id: i64, except: Option<i32>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM search_sections
            WHERE NOT in_deletion AND forum_id = $1 AND search_section_id IS DISTINCT FROM $2
        ) AS "taken!"
        "#,
        forum_id,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn cites_taken(except: Option<i32>, db: impl PgExecutor<'_>) -> Result<bool, CoreError> {
    sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM search_sections
            WHERE NOT in_deletion AND section_type = 'cites' AND search_section_id IS DISTINCT FROM $1
        ) AS "taken!"
        "#,
        except
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

async fn validate_target(
    errors: &mut FieldErrors,
    data: &SectionData,
    except: Option<i32>,
    db: &mut PgConnection,
) -> Result<(Option<SectionType>, Option<i64>), CoreError> {
    let Some(section_type) = SectionType::parse(data.section_type.trim()) else {
        errors.add("section_type", "Bitte wählen Sie eine gültige Art aus!");
        return Ok((None, None));
    };

    if section_type == SectionType::Cites {
        if cites_taken(except, &mut *db).await? {
            errors.add("section_type", CITES_TAKEN);
        }

        return Ok((Some(section_type), None));
    }

    let forum_id = data.forum_id.trim();

    if forum_id.is_empty() {
        errors.add("forum_id", "Bitte wählen Sie ein Forum aus!");
        return Ok((Some(section_type), None));
    }

    let forum_id = match forum_id.parse::<i64>() {
        Ok(forum_id) if forum_available(forum_id, &mut *db).await? => forum_id,

        _ => {
            errors.add("forum_id", "Bitte wählen Sie ein gültiges Forum aus!");
            return Ok((Some(section_type), None));
        }
    };

    if forum_taken(forum_id, except, &mut *db).await? {
        errors.add("forum_id", FORUM_TAKEN);
    }

    Ok((Some(section_type), Some(forum_id)))
}

async fn validate<'a>(
    data: &'a SectionData,
    existing: Option<&SearchSection>,
    db: &mut PgConnection,
) -> Result<ValidSection<'a>, CoreError> {
    let mut errors = FieldErrors::new();
    let name = data.name.trim();

    validations::required(&mut errors, "name", Some(name), "Bitte geben Sie einen Namen an!");
    validations::max_length(&mut errors, "name", Some(name), 255, "Der Name darf höchstens 255 Zeichen lang sein!");

    let except = existing.map(|section| section.search_section_id);

    if !name.is_empty() && name_taken(name, except, &mut *db).await? {
        errors.add("name", NAME_TAKEN);
    }

    let position = data.position.trim().parse::<i32>().ok();

    if position.is_none() {
        errors.add("position", "Bitte geben Sie eine ganze Zahl als Position an!");
    }

    let locked = match existing {
        Some(section) if section_document_count(section.search_section_id, &mut *db).await? > 0 => Some(section),
        _ => None,
    };

    let (section_type, forum_id) = match locked {
        Some(section) => (Some(section.section_type), section.forum_id),
        None => validate_target(&mut errors, data, except, db).await?,
    };

    errors.into_result()?;

    let (Some(position), Some(section_type)) = (position, section_type) else {
        return Err(CoreError::Validation(FieldErrors::new()));
    };

    Ok(ValidSection {
        name,
        position,
        section_type,
        forum_id,
        active_by_default: data.active_by_default,
    })
}

fn unique_violation(err: sqlx::Error) -> CoreError {
    let field =
        err.as_database_error()
            .and_then(|db_err| db_err.constraint())
            .and_then(|constraint| match constraint {
                "search_sections_name_idx" => Some(("name", NAME_TAKEN)),
                "search_sections_forum_id_idx" => Some(("forum_id", FORUM_TAKEN)),
                "search_sections_cites_idx" => Some(("section_type", CITES_TAKEN)),
                _ => None,
            });

    let Some((field, message)) = field else {
        return CoreError::from(err);
    };

    let mut errors = FieldErrors::new();
    errors.add(field, message);

    CoreError::Validation(errors)
}

pub async fn create_section(
    data: &SectionData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<SearchSection, CoreError> {
    let mut tx = db.begin().await?;
    let valid = validate(data, None, &mut tx).await?;

    let section = sqlx::query_as!(
        SearchSection,
        r#"
        INSERT INTO search_sections (name, position, section_type, forum_id, active_by_default)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING *
        "#,
        valid.name,
        valid.position,
        valid.section_type as SectionType,
        valid.forum_id,
        valid.active_by_default
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&section, Act::Create, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(section)
}

pub async fn update_section(
    search_section_id: i32,
    data: &SectionData,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<SearchSection>, CoreError> {
    let mut tx = db.begin().await?;

    let existing = sqlx::query_as!(
        SearchSection,
        "SELECT * FROM search_sections WHERE search_section_id = $1 AND NOT in_deletion FOR UPDATE",
        search_section_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(existing) = existing else {
        return Ok(None);
    };

    let valid = validate(data, Some(&existing), &mut tx).await?;

    let section = sqlx::query_as!(
        SearchSection,
        r#"
        UPDATE search_sections
        SET name = $1, position = $2, section_type = $3, forum_id = $4, active_by_default = $5
        WHERE search_section_id = $6
        RETURNING *
        "#,
        valid.name,
        valid.position,
        valid.section_type as SectionType,
        valid.forum_id,
        valid.active_by_default,
        search_section_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(unique_violation)?;

    auditing::audit(&section, Act::Update, Some(actor_id), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(section))
}

pub async fn start_section_deletion(
    search_section_id: i32,
    actor_id: i64,
    db: &mut PgConnection,
) -> Result<Option<SearchSection>, CoreError> {
    let mut tx = db.begin().await?;

    let section = sqlx::query_as!(
        SearchSection,
        r#"
        UPDATE search_sections
        SET in_deletion = true
        WHERE search_section_id = $1 AND NOT in_deletion
        RETURNING *
        "#,
        search_section_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(section) = section else {
        return Ok(None);
    };

    auditing::audit(&section, Act::Destroy, Some(actor_id), &mut tx).await?;
    cf_jobs::enqueue(DeleteSearchSectionJob { search_section_id }, EnqueueOpts::default(), &mut tx).await?;

    tx.commit().await?;

    Ok(Some(section))
}
