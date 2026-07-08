use cf_domains::media::Medium;
use cf_domains::messages::Message;
use jiff_sqlx::DateTime;
use sqlx::{Acquire, Postgres};

use crate::MessageBuilder;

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

#[derive(Debug, Default)]
pub struct MessageMediumBuilder {
    message_id: Option<i64>,
    medium_id: Option<i64>,
}

impl MessageMediumBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn message(mut self, message: &Message) -> Self {
        self.message_id = Some(message.message_id);
        self
    }

    pub fn medium(mut self, medium: &Medium) -> Self {
        self.medium_id = Some(medium.medium_id);
        self
    }

    pub fn medium_id(mut self, medium_id: i64) -> Self {
        self.medium_id = Some(medium_id);
        self
    }

    pub async fn create<'a, A>(self, db: A)
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        let message_id = match self.message_id {
            Some(mid) => mid,
            None => MessageBuilder::new().create(&mut *conn).await.message_id,
        };

        let medium_id = match self.medium_id {
            Some(mid) => mid,
            None => MediumBuilder::new().create(&mut *conn).await.medium_id,
        };

        cf_query_builder::insert()
            .table("messages_media")
            .set("message_id", message_id)
            .and_then(|q| q.set("medium_id", medium_id))
            .expect("failed to build message medium fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert message medium fixture");
    }
}
