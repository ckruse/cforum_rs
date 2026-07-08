use cf_domains::messages::Message;
use sqlx::{Acquire, Postgres};

use crate::MessageBuilder;

#[derive(Debug)]
pub struct ModerationQueueEntryBuilder {
    message_id: Option<i64>,
    reason: String,
    reported: i32,
    cleared: bool,
    resolution_action: Option<String>,
    closer_name: Option<String>,
}

impl Default for ModerationQueueEntryBuilder {
    fn default() -> Self {
        Self {
            message_id: None,
            reason: "spam".to_owned(),
            reported: 1,
            cleared: false,
            resolution_action: None,
            closer_name: None,
        }
    }
}

impl ModerationQueueEntryBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn message(mut self, message: &Message) -> Self {
        self.message_id = Some(message.message_id);
        self
    }

    pub fn message_id(mut self, message_id: i64) -> Self {
        self.message_id = Some(message_id);
        self
    }

    pub fn reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = reason.into();
        self
    }

    pub fn reported(mut self, reported: i32) -> Self {
        self.reported = reported;
        self
    }

    pub fn cleared(mut self, cleared: bool) -> Self {
        self.cleared = cleared;
        self
    }

    pub fn resolution_action(mut self, resolution_action: impl Into<String>) -> Self {
        self.resolution_action = Some(resolution_action.into());
        self
    }

    pub fn closer_name(mut self, closer_name: impl Into<String>) -> Self {
        self.closer_name = Some(closer_name.into());
        self
    }

    pub async fn create<'a, A>(self, db: A) -> i64
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");
        let now = super::now();

        let message_id = match self.message_id {
            Some(mid) => mid,
            None => MessageBuilder::new().create(&mut *conn).await.message_id,
        };

        cf_query_builder::insert()
            .table("moderation_queue")
            .set("message_id", message_id)
            .and_then(|q| q.set("reason", self.reason))
            .and_then(|q| q.set("reported", self.reported))
            .and_then(|q| q.set("cleared", self.cleared))
            .and_then(|q| q.set("resolution_action", self.resolution_action))
            .and_then(|q| q.set("closer_name", self.closer_name))
            .and_then(|q| q.set("created_at", now))
            .and_then(|q| q.set("updated_at", now))
            .expect("failed to build moderation queue entry fixture")
            .returning("moderation_queue_entry_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert moderation queue entry fixture")
    }
}
