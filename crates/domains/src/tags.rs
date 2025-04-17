use std::collections::HashMap;

use cf_core::CoreError;
use sqlx::PgExecutor;

use crate::slug::slugify;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Tag {
    pub tag_id: i64,
    pub tag_name: String,
    pub slug: String,
    pub suggest: bool,
    pub num_messages: i64,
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

pub async fn create(name: &str, slug: &str, db: impl PgExecutor<'_>) -> Result<Tag, CoreError> {
    sqlx::query_as!(
        Tag,
        r#"
        INSERT INTO tags (tag_name, slug, suggest) VALUES ($1, $2, true)
        ON CONFLICT ((LOWER(tag_name))) DO UPDATE SET tag_name = tags.tag_name
        RETURNING *
        "#,
        name,
        slug
    )
    .fetch_one(db)
    .await
    .map_err(CoreError::from)
}

pub async fn new_tag_problems(names: &[String], db: impl PgExecutor<'_>) -> Result<Vec<String>, CoreError> {
    let mut problems = vec![];
    let mut slugs: Vec<(String, &str)> = vec![];

    for name in names {
        let Some(slug) = slugify(name) else {
            problems.push(format!("„{name}“ ergibt keine gültige Adresse"));
            continue;
        };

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
