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

use cf_domains::forums::Forum;
use cf_domains::search::sections::{SearchSection, SectionType};
use sqlx::{Acquire, Postgres};

use crate::ForumBuilder;

#[derive(Debug)]
pub struct SearchSectionBuilder {
    name: Option<String>,
    position: i32,
    forum_id: Option<i64>,
    section_type: SectionType,
    active_by_default: bool,
    in_deletion: bool,
}

impl Default for SearchSectionBuilder {
    fn default() -> Self {
        Self {
            name: None,
            position: -1,
            forum_id: None,
            section_type: SectionType::Forum,
            active_by_default: false,
            in_deletion: false,
        }
    }
}

impl SearchSectionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn forum(mut self, forum: &Forum) -> Self {
        self.forum_id = Some(forum.forum_id);
        self.section_type = SectionType::Forum;
        self.name.get_or_insert_with(|| forum.name.clone());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn position(mut self, position: i32) -> Self {
        self.position = position;
        self
    }

    pub fn cites(mut self) -> Self {
        self.forum_id = None;
        self.section_type = SectionType::Cites;
        self
    }

    pub fn active_by_default(mut self, active_by_default: bool) -> Self {
        self.active_by_default = active_by_default;
        self
    }

    pub fn in_deletion(mut self, in_deletion: bool) -> Self {
        self.in_deletion = in_deletion;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> SearchSection
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut tx = db.begin().await.expect("failed to begin transaction");
        let name = self.name.unwrap_or_else(|| format!("section-{}", super::next_id()));

        let forum_id = match (self.section_type, self.forum_id) {
            (SectionType::Forum, None) => Some(ForumBuilder::new().create(&mut *tx).await.forum_id),
            (_, forum_id) => forum_id,
        };

        let section = cf_query_builder::insert()
            .table("search_sections")
            .set("name", name)
            .and_then(|q| q.set("position", self.position))
            .and_then(|q| q.set("forum_id", forum_id))
            .and_then(|q| q.set("section_type", self.section_type))
            .and_then(|q| q.set("active_by_default", self.active_by_default))
            .and_then(|q| q.set("in_deletion", self.in_deletion))
            .expect("failed to build search section fixture")
            .returning("*")
            .into_query_as::<SearchSection>()
            .fetch_one(&mut *tx)
            .await
            .expect("failed to insert search section fixture");

        tx.commit().await.expect("failed to commit search section fixture");

        section
    }
}

#[derive(Debug, Default)]
pub struct SearchDocumentBuilder {
    search_section_id: Option<i32>,
    forum_id: Option<i64>,
}

impl SearchDocumentBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn section(mut self, section: &SearchSection) -> Self {
        self.search_section_id = Some(section.search_section_id);
        self.forum_id = section.forum_id;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> i64
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut tx = db.begin().await.expect("failed to begin transaction");
        let id = super::next_id();

        let (search_section_id, forum_id) = match self.search_section_id {
            Some(search_section_id) => (search_section_id, self.forum_id),

            None => {
                let section = SearchSectionBuilder::new().create(&mut *tx).await;
                (section.search_section_id, section.forum_id)
            }
        };

        let document_id = cf_query_builder::insert()
            .table("search_documents")
            .set("search_section_id", search_section_id)
            .and_then(|q| q.set("forum_id", forum_id))
            .and_then(|q| q.set("url", format!("https://example.org/documents/{id}")))
            .and_then(|q| q.set("relevance", 1.0_f64))
            .and_then(|q| q.set("author", "Autor"))
            .and_then(|q| q.set("title", format!("Dokument {id}")))
            .and_then(|q| q.set("content", "Inhalt"))
            .and_then(|q| q.set("lang", "german"))
            .and_then(|q| q.set("tags", Vec::<String>::new()))
            .and_then(|q| q.set("document_created", super::now()))
            .expect("failed to build search document fixture")
            .returning("search_document_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *tx)
            .await
            .expect("failed to insert search document fixture");

        tx.commit().await.expect("failed to commit search document fixture");

        document_id
    }
}
