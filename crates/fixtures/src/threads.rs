use cf_domains::settings::OpenClose;
use cf_domains::threads::{Flags, Thread};
use jiff_sqlx::DateTime;
use sqlx::{Acquire, Postgres};

use crate::MessageBuilder;

#[derive(Debug)]
pub struct ThreadBuilder {
    forum_id: i64,
    tid: Option<i64>,
    slug: Option<String>,
    archived: bool,
    deleted: bool,
    sticky: bool,
    flags: Option<Flags>,
    created_at: Option<DateTime>,
    updated_at: Option<DateTime>,
    message: MessageBuilder,
}

impl ThreadBuilder {
    pub fn new(forum_id: i64) -> Self {
        Self {
            forum_id,
            tid: None,
            slug: None,
            archived: false,
            deleted: false,
            sticky: false,
            flags: None,
            created_at: None,
            updated_at: None,
            message: MessageBuilder::new(),
        }
    }

    pub fn tid(mut self, tid: i64) -> Self {
        self.tid = Some(tid);
        self
    }

    pub fn slug(mut self, slug: impl Into<String>) -> Self {
        self.slug = Some(slug.into());
        self
    }

    pub fn archived(mut self, archived: bool) -> Self {
        self.archived = archived;
        self
    }

    pub fn deleted(mut self, deleted: bool) -> Self {
        self.deleted = deleted;
        self
    }

    pub fn sticky(mut self, sticky: bool) -> Self {
        self.sticky = sticky;
        self
    }

    pub fn flags(mut self, flags: Flags) -> Self {
        self.flags = Some(flags);
        self
    }

    pub fn created_at(mut self, created_at: impl Into<DateTime>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub fn updated_at(mut self, updated_at: impl Into<DateTime>) -> Self {
        self.updated_at = Some(updated_at.into());
        self
    }

    pub fn message(mut self, message: MessageBuilder) -> Self {
        self.message = message;
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Thread
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut tx = db.begin().await.expect("failed to begin transaction");
        let id = super::next_id();
        let created_at = self.created_at.unwrap_or_else(super::now);
        let updated_at = self.updated_at.unwrap_or(created_at);

        let message_id: i64 = sqlx::query_scalar("SELECT nextval('messages_message_id_seq')")
            .fetch_one(&mut *tx)
            .await
            .expect("failed to reserve message id");

        let thread_id: i64 = cf_query_builder::insert()
            .table("threads")
            .set("forum_id", self.forum_id)
            .and_then(|q| q.set("tid", self.tid))
            .and_then(|q| q.set("message_id", message_id))
            .and_then(|q| q.set("slug", self.slug.unwrap_or_else(|| format!("thread-{id}"))))
            .and_then(|q| q.set("archived", self.archived))
            .and_then(|q| q.set("deleted", self.deleted))
            .and_then(|q| q.set("sticky", self.sticky))
            .and_then(|q| q.set("flags", sqlx::types::Json(self.flags.unwrap_or_default())))
            .and_then(|q| q.set("created_at", created_at))
            .and_then(|q| q.set("updated_at", updated_at))
            .and_then(|q| q.set("latest_message", created_at))
            .expect("failed to build thread fixture")
            .returning("thread_id")
            .into_query_scalar::<i64>()
            .fetch_one(&mut *tx)
            .await
            .expect("failed to insert thread fixture");

        self.message
            .root_of(message_id, thread_id, self.forum_id, created_at)
            .create(&mut *tx)
            .await;

        // the message insert trigger updates latest_message, so reload the thread
        let thread = sqlx::query_as::<_, Thread>("SELECT * FROM threads WHERE thread_id = $1")
            .bind(thread_id)
            .fetch_one(&mut *tx)
            .await
            .expect("failed to reload thread fixture");

        tx.commit().await.expect("failed to commit thread fixture");

        thread
    }
}

#[derive(Debug)]
pub struct InvisibleThreadBuilder {
    user_id: i64,
    thread_id: i64,
}

impl InvisibleThreadBuilder {
    pub fn new(user_id: i64, thread_id: i64) -> Self {
        Self { user_id, thread_id }
    }

    pub async fn create<'a, A>(self, db: A)
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        cf_query_builder::insert()
            .table("invisible_threads")
            .set("user_id", self.user_id)
            .and_then(|q| q.set("thread_id", self.thread_id))
            .expect("failed to build invisible thread fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert invisible thread fixture");
    }
}

#[derive(Debug)]
pub struct OpenedClosedThreadBuilder {
    user_id: i64,
    thread_id: i64,
    state: OpenClose,
}

impl OpenedClosedThreadBuilder {
    pub fn new(user_id: i64, thread_id: i64, state: OpenClose) -> Self {
        Self {
            user_id,
            thread_id,
            state,
        }
    }

    pub async fn create<'a, A>(self, db: A)
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        cf_query_builder::insert()
            .table("opened_closed_threads")
            .set("user_id", self.user_id)
            .and_then(|q| q.set("thread_id", self.thread_id))
            .and_then(|q| q.set("state", self.state))
            .expect("failed to build opened/closed thread fixture")
            .into_query()
            .execute(&mut *conn)
            .await
            .expect("failed to insert opened/closed thread fixture");
    }
}
