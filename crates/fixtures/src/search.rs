use cf_domains::forums::Forum;
use cf_domains::search::sections::{SearchSection, SectionType};
use sqlx::{Acquire, Postgres};

#[derive(Debug)]
pub struct SearchSectionBuilder {
    name: Option<String>,
    position: i32,
    forum_id: Option<i64>,
    section_type: SectionType,
}

impl Default for SearchSectionBuilder {
    fn default() -> Self {
        Self {
            name: None,
            position: -1,
            forum_id: None,
            section_type: SectionType::Forum,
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

    pub fn section_type(mut self, section_type: SectionType) -> Self {
        self.section_type = section_type;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> SearchSection
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let name = self.name.unwrap_or_else(|| format!("section-{}", super::next_id()));

        cf_query_builder::insert()
            .table("search_sections")
            .set("name", name)
            .and_then(|q| q.set("position", self.position))
            .and_then(|q| q.set("forum_id", self.forum_id))
            .and_then(|q| q.set("section_type", self.section_type))
            .expect("failed to build search section fixture")
            .returning("*")
            .into_query_as::<SearchSection>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert search section fixture")
    }
}
