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

use std::collections::HashMap;

use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use serde::Serialize;
use serde_json::json;
use sqlx::error::ErrorKind;
use sqlx::{Connection, PgConnection, PgExecutor};

use crate::auditing::{self, Act, Auditable};
use crate::effects::Effects;
use crate::page_cache::Site;
use crate::search::IndexMessageJob;
use crate::slug::slugify;

pub mod messages;
pub mod synonyms;

pub use messages::{RelatedTag, TagCursor, TaggedMessages, messages_for_tag, related_tags, thread_tags};

pub const MAX_NAME_LENGTH: usize = 250;
pub const MAX_NEW_TAG_LENGTH: usize = 50;
const RESERVED_SLUGS: &[&str] = &["new"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct Tag {
    pub tag_id: i64,
    pub tag_name: String,
    pub slug: String,
    pub suggest: bool,
    pub num_messages: i64,
}

impl Auditable for Tag {
    const RELATION: &'static str = "tags";

    fn audit_id(&self) -> i64 {
        self.tag_id
    }

    async fn serialize(&self, db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        let synonyms = synonyms::list_synonyms(self.tag_id, &mut *db).await?;
        let mut json = auditing::to_json(self)?;

        json["synonyms"] = synonyms
            .iter()
            .map(|synonym| json!({ "synonym": synonym.synonym, "tag": { "tag_name": self.tag_name, "tag_id": self.tag_id } }))
            .collect();

        Ok(json)
    }
}

pub async fn list_tags(db: impl PgExecutor<'_>) -> Result<Vec<Tag>, CoreError> {
    sqlx::query_as!(Tag, "SELECT * FROM tags ORDER BY LOWER(tag_name)")
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TagChoice {
    pub tag_id: i64,
    pub tag_name: String,
    pub num_messages: i64,
    pub suggest: bool,
    pub synonyms: Vec<String>,
}

pub async fn list_with_synonyms(db: impl PgExecutor<'_>) -> Result<Vec<TagChoice>, CoreError> {
    sqlx::query_as!(
        TagChoice,
        r#"
        SELECT
            t.tag_id,
            t.tag_name,
            t.num_messages,
            t.suggest,
            ARRAY(SELECT s.synonym FROM tag_synonyms s WHERE s.tag_id = t.tag_id ORDER BY LOWER(s.synonym)) AS "synonyms!"
        FROM tags t
        ORDER BY t.num_messages DESC, LOWER(t.tag_name)
        "#
    )
    .fetch_all(db)
    .await
    .map_err(CoreError::from)
}

pub async fn get_tag_by_slug(slug: &str, db: impl PgExecutor<'_>) -> Result<Option<Tag>, CoreError> {
    sqlx::query_as!(Tag, "SELECT * FROM tags WHERE slug = $1", slug.to_lowercase())
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn list_for_messages(
    message_ids: &[i64],
    db: impl PgExecutor<'_>,
) -> Result<HashMap<i64, Vec<Tag>>, CoreError> {
    if message_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = sqlx::query!(
        r#"
        SELECT mt.message_id, t.tag_id, t.tag_name, t.slug, t.suggest, t.num_messages
        FROM messages_tags mt
        INNER JOIN tags t USING (tag_id)
        WHERE mt.message_id = ANY($1)
        ORDER BY mt.message_id, t.tag_name, t.tag_id
        "#,
        message_ids
    )
    .fetch_all(db)
    .await?;

    let mut tags: HashMap<i64, Vec<Tag>> = HashMap::new();

    for row in rows {
        let tag = Tag {
            tag_id: row.tag_id,
            tag_name: row.tag_name,
            slug: row.slug,
            suggest: row.suggest,
            num_messages: row.num_messages,
        };

        tags.entry(row.message_id).or_default().push(tag);
    }

    Ok(tags)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedTags {
    pub tags: Vec<Tag>,
    pub unknown: Vec<String>,
}

pub async fn resolve(names: &[String], db: impl PgExecutor<'_>) -> Result<ResolvedTags, CoreError> {
    if names.is_empty() {
        return Ok(ResolvedTags::default());
    }

    let lowered = names.iter().map(|name| name.to_lowercase()).collect::<Vec<_>>();

    let rows = sqlx::query!(
        r#"
        SELECT LOWER(t.tag_name) AS "name!", t.tag_id AS "tag_id!", t.tag_name AS "tag_name!", t.slug AS "slug!",
               t.suggest AS "suggest!", t.num_messages AS "num_messages!"
        FROM tags t
        WHERE LOWER(t.tag_name) = ANY($1)

        UNION ALL

        SELECT LOWER(s.synonym), t.tag_id, t.tag_name, t.slug, t.suggest, t.num_messages
        FROM tag_synonyms s
        INNER JOIN tags t USING (tag_id)
        WHERE LOWER(s.synonym) = ANY($1)
        "#,
        &lowered
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|row| {
        let tag = Tag {
            tag_id: row.tag_id,
            tag_name: row.tag_name,
            slug: row.slug,
            suggest: row.suggest,
            num_messages: row.num_messages,
        };

        (row.name, tag)
    })
    .collect::<Vec<_>>();

    let mut resolved = ResolvedTags::default();

    for (name, lowered) in names.iter().zip(&lowered) {
        match rows.iter().find(|(row_name, _)| row_name == lowered) {
            Some((_, tag)) if resolved.tags.contains(tag) => {}
            Some((_, tag)) => resolved.tags.push(tag.clone()),
            None => resolved.unknown.push(name.clone()),
        }
    }

    Ok(resolved)
}

pub async fn create(name: &str, slug: &str, user_id: Option<i64>, db: &mut PgConnection) -> Result<Tag, CoreError> {
    let row = sqlx::query!(
        r#"
        INSERT INTO tags (tag_name, slug, suggest) VALUES ($1, $2, true)
        ON CONFLICT ((LOWER(tag_name))) DO UPDATE SET tag_name = tags.tag_name
        RETURNING tag_id, tag_name, slug, suggest, num_messages, (xmax = 0) AS "inserted!"
        "#,
        name,
        slug
    )
    .fetch_one(&mut *db)
    .await?;

    let tag = Tag {
        tag_id: row.tag_id,
        tag_name: row.tag_name,
        slug: row.slug,
        suggest: row.suggest,
        num_messages: row.num_messages,
    };

    if row.inserted {
        auditing::audit(&tag, Act::Create, user_id, &mut *db).await?;
    }

    Ok(tag)
}

pub async fn new_tag_problems(names: &[String], db: impl PgExecutor<'_>) -> Result<Vec<String>, CoreError> {
    let mut problems = vec![];
    let mut slugs: Vec<(String, &str)> = vec![];

    for name in names {
        if name.chars().count() > MAX_NEW_TAG_LENGTH {
            problems.push(format!("„{name}“ ist zu lang (höchstens {MAX_NEW_TAG_LENGTH} Zeichen)"));
            continue;
        }

        let Some(slug) = slugify(name) else {
            problems.push(format!("„{name}“ ergibt keine gültige Adresse"));
            continue;
        };

        if RESERVED_SLUGS.contains(&slug.as_str()) {
            problems.push(format!("„{name}“ ist als Tag-Name reserviert"));
            continue;
        }

        match slugs.iter().find(|(other_slug, _)| *other_slug == slug) {
            Some((_, other)) => problems.push(format!("„{name}“ hätte dieselbe Adresse wie „{other}“")),
            None => slugs.push((slug, name)),
        }
    }

    if slugs.is_empty() {
        return Ok(problems);
    }

    let wanted = slugs.iter().map(|(slug, _)| slug.clone()).collect::<Vec<_>>();
    let existing = sqlx::query!("SELECT tag_name, slug FROM tags WHERE slug = ANY($1)", &wanted)
        .fetch_all(db)
        .await?;

    for (slug, name) in &slugs {
        if let Some(tag) = existing.iter().find(|tag| tag.slug == *slug) {
            problems.push(format!("„{name}“ hätte dieselbe Adresse wie das Tag „{}“", tag.tag_name));
        }
    }

    Ok(problems)
}

pub async fn get_tag_by_id(tag_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Tag>, CoreError> {
    sqlx::query_as!(Tag, "SELECT * FROM tags WHERE tag_id = $1", tag_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn name_problems(name: &str, except: Option<i64>, db: &mut PgConnection) -> Result<FieldErrors, CoreError> {
    let mut errors = FieldErrors::new();

    if name.is_empty() {
        errors.add("tag_name", "darf nicht leer sein");
        return Ok(errors);
    }

    if name.chars().count() > MAX_NAME_LENGTH {
        errors.add("tag_name", format!("darf höchstens {MAX_NAME_LENGTH} Zeichen lang sein"));
    }

    let taken = sqlx::query_scalar!(
        "SELECT tag_name FROM tags WHERE LOWER(tag_name) = LOWER($1) AND tag_id IS DISTINCT FROM $2",
        name,
        except
    )
    .fetch_optional(&mut *db)
    .await?;

    if taken.is_some() {
        errors.add("tag_name", "ist bereits vergeben");
    }

    let synonym_of = sqlx::query_scalar!(
        r#"
        SELECT t.tag_name
        FROM tag_synonyms s
        INNER JOIN tags t USING (tag_id)
        WHERE LOWER(s.synonym) = LOWER($1) AND s.tag_id IS DISTINCT FROM $2
        "#,
        name,
        except
    )
    .fetch_optional(&mut *db)
    .await?;

    if let Some(tag_name) = synonym_of {
        errors.add("tag_name", format!("ist bereits ein Synonym von „{tag_name}“"));
    }

    let Some(slug) = slugify(name) else {
        errors.add("tag_name", "ergibt keine gültige Adresse");
        return Ok(errors);
    };

    if RESERVED_SLUGS.contains(&slug.as_str()) {
        errors.add("tag_name", "ist reserviert");
        return Ok(errors);
    }

    if taken.is_none() {
        let same_slug = sqlx::query_scalar!(
            "SELECT tag_name FROM tags WHERE slug = $1 AND tag_id IS DISTINCT FROM $2",
            slug,
            except
        )
        .fetch_optional(&mut *db)
        .await?;

        if let Some(tag_name) = same_slug {
            errors.add("tag_name", format!("hätte dieselbe Adresse wie das Tag „{tag_name}“"));
        }
    }

    Ok(errors)
}

pub async fn create_tag(
    name: &str,
    suggest: bool,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<(Tag, Effects), CoreError> {
    let mut tx = db.begin().await?;

    name_problems(name, None, &mut tx).await?.into_result()?;

    let slug = slugify(name).ok_or_else(|| CoreError::General(format!("tag {name:?} has no slug")))?;

    let tag = sqlx::query_as!(
        Tag,
        "INSERT INTO tags (tag_name, slug, suggest) VALUES ($1, $2, $3) RETURNING *",
        name,
        slug,
        suggest
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| conflict_error(err, "tag_name"))?;

    auditing::audit(&tag, Act::Create, user_id, &mut tx).await?;

    tx.commit().await?;

    Ok((tag, Effects::new().page(Site::Forum, "/tags")))
}

pub async fn update_tag(
    original: &Tag,
    name: &str,
    suggest: bool,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<(Tag, Effects), CoreError> {
    let mut tx = db.begin().await?;

    name_problems(name, Some(original.tag_id), &mut tx)
        .await?
        .into_result()?;

    let slug = slugify(name).ok_or_else(|| CoreError::General(format!("tag {name:?} has no slug")))?;

    let tag = sqlx::query_as!(
        Tag,
        "UPDATE tags SET tag_name = $2, slug = $3, suggest = $4 WHERE tag_id = $1 RETURNING *",
        original.tag_id,
        name,
        slug,
        suggest
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| conflict_error(err, "tag_name"))?;

    auditing::audit(&tag, Act::Update, user_id, &mut tx).await?;

    if tag.tag_name != original.tag_name {
        let message_ids = message_ids(tag.tag_id, &mut *tx).await?;
        reindex(&message_ids, &mut tx).await?;
    }

    tx.commit().await?;

    Ok((tag, Effects::new().all_pages()))
}

pub async fn message_ids(tag_id: i64, db: impl PgExecutor<'_>) -> Result<Vec<i64>, CoreError> {
    sqlx::query_scalar!("SELECT message_id FROM messages_tags WHERE tag_id = $1", tag_id)
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub async fn merge(old: &Tag, new: &Tag, user_id: Option<i64>, db: &mut PgConnection) -> Result<Effects, CoreError> {
    if old.tag_id == new.tag_id {
        let mut errors = FieldErrors::new();
        errors.add("existing_tag_id", "Bitte wählen Sie ein anderes Tag aus.");
        return Err(CoreError::Validation(errors));
    }

    let mut tx = db.begin().await?;

    auditing::audit(old, Act::Merge, user_id, &mut tx).await?;

    let message_ids = message_ids(old.tag_id, &mut *tx).await?;

    sqlx::query!(
        r#"
        INSERT INTO messages_tags (message_id, tag_id)
        SELECT DISTINCT message_id, $2::bigint FROM messages_tags WHERE tag_id = $1
        ON CONFLICT DO NOTHING
        "#,
        old.tag_id,
        new.tag_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!("UPDATE tag_synonyms SET tag_id = $2 WHERE tag_id = $1", old.tag_id, new.tag_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query!("DELETE FROM tags WHERE tag_id = $1", old.tag_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query!(
        "INSERT INTO tag_synonyms (tag_id, synonym) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        new.tag_id,
        old.tag_name
    )
    .execute(&mut *tx)
    .await?;

    auditing::audit(new, Act::Merge, user_id, &mut tx).await?;
    reindex(&message_ids, &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new().all_pages())
}

pub async fn delete_tag(tag: &Tag, user_id: Option<i64>, db: &mut PgConnection) -> Result<Effects, CoreError> {
    let mut tx = db.begin().await?;

    let message_ids = message_ids(tag.tag_id, &mut *tx).await?;

    auditing::audit(tag, Act::Destroy, user_id, &mut tx).await?;

    sqlx::query!("DELETE FROM tags WHERE tag_id = $1", tag.tag_id)
        .execute(&mut *tx)
        .await?;

    reindex(&message_ids, &mut tx).await?;

    tx.commit().await?;

    Ok(Effects::new().all_pages())
}

async fn reindex(message_ids: &[i64], db: &mut PgConnection) -> Result<(), CoreError> {
    cf_jobs::enqueue_many(message_ids.iter().map(|&message_id| IndexMessageJob { message_id }), db).await?;

    Ok(())
}

pub(crate) fn conflict_error(err: sqlx::Error, field: &str) -> CoreError {
    let unique = err
        .as_database_error()
        .is_some_and(|db_err| db_err.kind() == ErrorKind::UniqueViolation);

    if !unique {
        return CoreError::from(err);
    }

    let mut errors = FieldErrors::new();
    errors.add(field, "ist bereits vergeben");
    CoreError::Validation(errors)
}
