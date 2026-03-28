use cf_domains::forums::{self, Forum};
use cf_domains::messages::{Message, MessageRef};
use cf_domains::threads::Thread;
use sqlx::PgPool;

pub struct Located {
    pub forum: Forum,
    pub thread: Thread,
    pub message: Message,
}

impl Located {
    pub fn target(&self) -> MessageRef<'_> {
        MessageRef {
            forum: &self.forum,
            thread: &self.thread,
            message: &self.message,
        }
    }
}

pub async fn locate(message: &Message, db: &PgPool) -> (Forum, Thread) {
    let forum = forums::list_forums(db)
        .await
        .unwrap()
        .into_iter()
        .find(|forum| forum.forum_id == message.forum_id)
        .unwrap();

    let thread = sqlx::query_as("SELECT * FROM threads WHERE thread_id = $1")
        .bind(message.thread_id)
        .fetch_one(db)
        .await
        .unwrap();

    (forum, thread)
}

pub async fn located(message: &Message, db: &PgPool) -> Located {
    let (forum, thread) = locate(message, db).await;

    Located {
        forum,
        thread,
        message: message.clone(),
    }
}

pub async fn queued_message_ids(job_name: &str, db: &PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT (payload->>'message_id')::bigint FROM jobs WHERE job_name = $1 ORDER BY id")
        .bind(job_name)
        .fetch_all(db)
        .await
        .unwrap()
}
