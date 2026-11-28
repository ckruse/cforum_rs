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
use cf_core::validations::FieldErrors;
use serde_json::json;
use sqlx::{Acquire, PgConnection, PgExecutor, Postgres};

use super::{Tag, conflict_error, get_tag_by_id};
use crate::auditing::{self, Act, Auditable};
use crate::effects::Effects;
use crate::page_cache::Site;

pub const MAX_SYNONYM_LENGTH: usize = 250;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Synonym {
    pub tag_synonym_id: i64,
    pub tag_id: i64,
    pub synonym: String,
}

impl Auditable for Synonym {
    const RELATION: &'static str = "tag_synonyms";

    fn audit_id(&self) -> i64 {
        self.tag_synonym_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let tag = get_tag_by_id(self.tag_id, &mut *db)
            .await?
            .ok_or_else(|| CoreError::General(format!("tag {} of synonym not found", self.tag_id)))?;

        Ok(json!({ "synonym": self.synonym, "tag": { "tag_name": tag.tag_name, "tag_id": tag.tag_id } }))
    }
}

pub async fn list_synonyms(tag_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<Synonym>, CoreError> {
    sqlx::query_as!(Synonym, "SELECT * FROM tag_synonyms WHERE tag_id = $1 ORDER BY LOWER(synonym)", tag_id)
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn get_synonym(
    tag_id: i64,
    tag_synonym_id: i64,
    db: impl PgExecutor<'_>,
) -> Result<Option<Synonym>, CoreError> {
    sqlx::query_as!(
        Synonym,
        "SELECT * FROM tag_synonyms WHERE tag_synonym_id = $1 AND tag_id = $2",
        tag_synonym_id,
        tag_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub async fn synonym_problems(
    synonym: &str,
    except: Option<i64>,
    db: &mut PgConnection,
) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    if synonym.is_empty() {
        errors.add("synonym", "darf nicht leer sein");
        return Ok(errors);
    }

    if synonym.chars().count() > MAX_SYNONYM_LENGTH {
        errors.add("synonym", format!("darf höchstens {MAX_SYNONYM_LENGTH} Zeichen lang sein"));
    }

    let synonym_of = sqlx::query_scalar!(
        r#"
        SELECT t.tag_name
        FROM tag_synonyms s
        INNER JOIN tags t USING (tag_id)
        WHERE LOWER(s.synonym) = LOWER($1) AND s.tag_synonym_id IS DISTINCT FROM $2
        "#,
        synonym,
        except
    )
    .fetch_optional(&mut *db)
    .await?;

    if let Some(tag_name) = synonym_of {
        errors.add("synonym", format!("ist bereits ein Synonym von „{tag_name}“"));
    }

    let tag = sqlx::query_scalar!("SELECT tag_name FROM tags WHERE LOWER(tag_name) = LOWER($1)", synonym)
        .fetch_optional(&mut *db)
        .await?;

    if let Some(tag_name) = tag {
        errors.add("synonym", format!("ist bereits der Name des Tags „{tag_name}“"));
    }

    Ok(errors)
}

fn tag_page(tag: &Tag) -> Effects {
    Effects::new().page(Site::Forum, format!("/tags/{}", tag.slug))
}

pub async fn create_synonym(
    tag: &Tag,
    synonym: &str,
    user_id: Option<i64>,
    db: impl Acquire<'_, Database = Postgres>,
) -> Result<(Synonym, Effects), CoreError> {
    let mut tx = db.begin().await?;

    synonym_problems(synonym, None, &mut tx).await?.into_result()?;

    let synonym = sqlx::query_as!(
        Synonym,
        "INSERT INTO tag_synonyms (tag_id, synonym) VALUES ($1, $2) RETURNING *",
        tag.tag_id,
        synonym
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| conflict_error(err, "synonym"))?;

    auditing::audit(&synonym, Act::Create, user_id, &mut tx).await?;
    tx.commit().await?;

    Ok((synonym, tag_page(tag)))
}

pub async fn update_synonym(
    tag: &Tag,
    tag_synonym_id: i64,
    synonym: &str,
    user_id: Option<i64>,
    db: impl Acquire<'_, Database = Postgres>,
) -> Result<(Synonym, Effects), CoreError> {
    let mut tx = db.begin().await?;

    synonym_problems(synonym, Some(tag_synonym_id), &mut tx)
        .await?
        .into_result()?;

    let synonym = sqlx::query_as!(
        Synonym,
        "UPDATE tag_synonyms SET synonym = $2 WHERE tag_synonym_id = $1 RETURNING *",
        tag_synonym_id,
        synonym
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| conflict_error(err, "synonym"))?;

    auditing::audit(&synonym, Act::Update, user_id, &mut tx).await?;
    tx.commit().await?;

    Ok((synonym, tag_page(tag)))
}

pub async fn delete_synonym(
    tag: &Tag,
    synonym: &Synonym,
    user_id: Option<i64>,
    db: impl Acquire<'_, Database = Postgres>,
) -> Result<Effects, CoreError> {
    let mut tx = db.begin().await?;

    auditing::audit(synonym, Act::Destroy, user_id, &mut tx).await?;

    sqlx::query!("DELETE FROM tag_synonyms WHERE tag_synonym_id = $1", synonym.tag_synonym_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(tag_page(tag))
}
