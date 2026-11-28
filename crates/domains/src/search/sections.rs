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

use std::sync::Arc;

use cf_core::CoreError;
use serde::Serialize;
use sqlx::{PgConnection, PgExecutor};

use crate::auditing::{self, Auditable};
use crate::forums::Forum;

mod admin;

pub use admin::{
    AdminListedSection, SectionData, create_section, get_section, list_admin_sections, next_position,
    section_document_count, start_section_deletion, update_section,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq, sqlx::Type, Serialize)]
#[sqlx(type_name = "varchar", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum SectionType {
    Forum,
    Cites,
}

impl SectionType {
    pub const ALL: [SectionType; 2] = [SectionType::Forum, SectionType::Cites];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Forum => "forum",
            Self::Cites => "cites",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct SearchSection {
    pub search_section_id: i32,
    pub name: String,
    pub position: i32,
    pub active_by_default: bool,
    pub forum_id: Option<i64>,
    pub section_type: SectionType,
    pub in_deletion: bool,
}

impl Auditable for SearchSection {
    const RELATION: &'static str = "search_sections";

    fn audit_id(&self) -> i64 {
        i64::from(self.search_section_id)
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<serde_json::Value, CoreError> {
        auditing::to_json(self)
    }
}

pub async fn list_sections(db: impl PgExecutor<'_>) -> Result<Vec<SearchSection>, CoreError> {
    sqlx::query_as!(
        SearchSection,
        r#"
        SELECT * FROM search_sections
        WHERE NOT in_deletion
        ORDER BY position, search_section_id
        "#
    )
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
        ON CONFLICT DO NOTHING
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
        ON CONFLICT DO NOTHING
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
