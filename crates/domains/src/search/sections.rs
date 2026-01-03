use std::sync::Arc;

use cf_core::CoreError;
use sqlx::PgExecutor;

use crate::forums::Forum;

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "lowercase")]
pub enum SectionType {
    Forum,
    Cites,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SearchSection {
    pub search_section_id: i32,
    pub name: String,
    pub position: i32,
    pub active_by_default: bool,
    pub forum_id: Option<i64>,
    pub section_type: SectionType,
}

pub async fn list_sections(db: impl PgExecutor<'_>) -> Result<Vec<SearchSection>, CoreError> {
    sqlx::query_as!(SearchSection, "SELECT * FROM search_sections ORDER BY position, search_section_id")
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub fn find_forum_section(sections: &[Arc<SearchSection>], forum_id: i64) -> Option<i32> {
    sections
        .iter()
        .find(|section| section.forum_id == Some(forum_id))
        .map(|section| section.search_section_id)
}

pub async fn create_forum_section(forum: &Forum, db: impl PgExecutor<'_>) -> Result<Option<SearchSection>, CoreError> {
    sqlx::query_as!(
        SearchSection,
        r#"
        INSERT INTO search_sections (name, position, forum_id, section_type)
        VALUES ($1, -1, $2, 'forum')
        ON CONFLICT (name) DO NOTHING
        RETURNING *
        "#,
        forum.name,
        forum.forum_id
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub fn find_cites_section(sections: &[Arc<SearchSection>]) -> Option<i32> {
    sections
        .iter()
        .find(|section| section.section_type == SectionType::Cites)
        .map(|section| section.search_section_id)
}

pub async fn create_cites_section(db: impl PgExecutor<'_>) -> Result<Option<SearchSection>, CoreError> {
    sqlx::query_as!(
        SearchSection,
        r#"
        INSERT INTO search_sections (name, position, section_type)
        VALUES ('Zitate', -1, 'cites')
        ON CONFLICT (name) DO NOTHING
        RETURNING *
        "#
    )
    .fetch_optional(db)
    .await
    .map_err(CoreError::from)
}

pub fn visible_sections(sections: &[Arc<SearchSection>], visible_forums: &[Arc<Forum>]) -> Vec<Arc<SearchSection>> {
    sections
        .iter()
        .filter(|section| match section.forum_id {
            Some(forum_id) => visible_forums.iter().any(|forum| forum.forum_id == forum_id),
            None => true,
        })
        .cloned()
        .collect()
}

pub fn header_sections(visible: &[Arc<SearchSection>], current_forum: Option<&Forum>, on_cites: bool) -> Vec<i32> {
    if on_cites {
        return find_cites_section(visible).into_iter().collect();
    }

    if let Some(forum) = current_forum {
        return find_forum_section(visible, forum.forum_id).into_iter().collect();
    }

    forum_section_ids(visible)
}

pub fn forum_section_ids(visible: &[Arc<SearchSection>]) -> Vec<i32> {
    visible
        .iter()
        .filter(|section| section.section_type == SectionType::Forum)
        .map(|section| section.search_section_id)
        .collect()
}
