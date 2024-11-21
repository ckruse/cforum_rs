use std::collections::HashMap;

use cf_core::CoreError;
use sqlx::PgExecutor;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Tag {
    pub tag_id: i64,
    pub tag_name: String,
    pub slug: String,
}

#[derive(sqlx::FromRow)]
struct MessageTag {
    message_id: i64,
    #[sqlx(flatten)]
    tag: Tag,
}

pub async fn list_for_messages(
    message_ids: &[i64],
    db: impl PgExecutor<'_>,
) -> Result<HashMap<i64, Vec<Tag>>, CoreError> {
    if message_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows: Vec<MessageTag> = sqlx::query_as(
        r#"
        SELECT mt.message_id, t.tag_id, t.tag_name, t.slug
        FROM messages_tags mt
        INNER JOIN tags t USING (tag_id)
        WHERE mt.message_id = ANY($1)
        ORDER BY mt.message_id, t.tag_name, t.tag_id
        "#,
    )
    .bind(message_ids)
    .fetch_all(db)
    .await?;

    let mut tags: HashMap<i64, Vec<Tag>> = HashMap::new();

    for row in rows {
        tags.entry(row.message_id).or_default().push(row.tag);
    }

    Ok(tags)
}
