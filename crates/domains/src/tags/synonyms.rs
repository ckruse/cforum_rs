use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use sqlx::{PgConnection, PgExecutor};

use super::conflict_error;

pub const MAX_SYNONYM_LENGTH: usize = 250;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Synonym {
    pub tag_synonym_id: i64,
    pub tag_id: i64,
    pub synonym: String,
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

pub async fn create_synonym(tag_id: i64, synonym: &str, db: impl PgExecutor<'_>) -> Result<Synonym, CoreError> {
    sqlx::query_as!(Synonym, "INSERT INTO tag_synonyms (tag_id, synonym) VALUES ($1, $2) RETURNING *", tag_id, synonym)
        .fetch_one(db)
        .await
        .map_err(|err| conflict_error(err, "synonym"))
}

pub async fn update_synonym(tag_synonym_id: i64, synonym: &str, db: impl PgExecutor<'_>) -> Result<Synonym, CoreError> {
    sqlx::query_as!(
        Synonym,
        "UPDATE tag_synonyms SET synonym = $2 WHERE tag_synonym_id = $1 RETURNING *",
        tag_synonym_id,
        synonym
    )
    .fetch_one(db)
    .await
    .map_err(|err| conflict_error(err, "synonym"))
}

pub async fn delete_synonym(tag_synonym_id: i64, db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    sqlx::query!("DELETE FROM tag_synonyms WHERE tag_synonym_id = $1", tag_synonym_id)
        .execute(db)
        .await?;

    Ok(())
}
