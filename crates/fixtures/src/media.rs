use cf_domains::media::Medium;
use jiff_sqlx::DateTime;
use sqlx::{Acquire, Postgres};

#[derive(Debug, Default)]
pub struct MediumBuilder {
    filename: Option<String>,
    created_at: Option<DateTime>,
}

impl MediumBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn filename(mut self, filename: impl Into<String>) -> Self {
        self.filename = Some(filename.into());
        self
    }

    pub fn created_at(mut self, created_at: impl Into<DateTime>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Medium
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let filename = self
            .filename
            .unwrap_or_else(|| format!("image-{}.png", super::next_id()));
        let created_at = self.created_at.unwrap_or_else(super::now);

        cf_query_builder::insert()
            .table("media")
            .set("filename", filename.clone())
            .and_then(|q| q.set("orig_name", filename))
            .and_then(|q| q.set("content_type", "image/png"))
            .and_then(|q| q.set("created_at", created_at))
            .and_then(|q| q.set("updated_at", created_at))
            .expect("failed to build medium fixture")
            .returning("*")
            .into_query_as::<Medium>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert medium fixture")
    }
}
