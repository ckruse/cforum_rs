use std::collections::HashMap;

use cf_core::CoreError;
use jiff_sqlx::DateTime;
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, PgPool};

use crate::messages::Message;
use crate::settings::{OpenClose, SortOrder};
use crate::visibility::Visibility;
use crate::{accounts, messages, tags};

pub mod query;
pub mod tree;

pub use query::ThreadQuery;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub struct Flags {
    #[serde(default, with = "cf_core::serde_tools::yes_no")]
    pub no_archive: bool,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Thread {
    pub thread_id: i64,
    pub forum_id: i64,
    pub tid: Option<i64>,
    pub message_id: i64,

    pub slug: String,
    pub archived: bool,
    pub deleted: bool,
    pub sticky: bool,
    pub flags: sqlx::types::Json<Flags>,

    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub latest_message: DateTime,

    #[sqlx(default)]
    pub open_state: Option<OpenClose>,

    #[sqlx(skip)]
    pub messages: Vec<Message>,
}

impl Thread {
    pub fn root(&self) -> Option<&Message> {
        self.messages.iter().find(|m| m.message_id == self.message_id)
    }

    pub fn answer_count(&self) -> usize {
        self.messages.iter().filter(|m| m.message_id != self.message_id).count()
    }

    pub fn first_unread(&self) -> Option<&Message> {
        self.messages.iter().find(|m| !m.is_read)
    }

    pub fn newest_message(&self) -> Option<&Message> {
        self.messages.last()
    }

    pub fn tree(&self, order: SortOrder) -> Option<tree::Node<'_>> {
        tree::build(&self.messages, self.message_id, order)
    }
}

pub async fn load_messages(threads: &mut [Thread], vis: &Visibility, db: &PgPool) -> Result<(), CoreError> {
    let thread_ids = threads.iter().map(|t| t.thread_id).collect::<Vec<_>>();
    let messages = messages::list_for_threads(&thread_ids, vis, db).await?;

    let mut user_ids = messages.iter().filter_map(|m| m.user_id).collect::<Vec<_>>();
    user_ids.sort_unstable();
    user_ids.dedup();

    let authors = accounts::load_authors(&user_ids, db).await?;
    let mut by_thread: HashMap<i64, Vec<Message>> = HashMap::new();

    for mut message in messages {
        message.user = message.user_id.and_then(|id| authors.get(&id).cloned());
        by_thread.entry(message.thread_id).or_default().push(message);
    }

    for thread in threads.iter_mut() {
        thread.messages = by_thread.remove(&thread.thread_id).unwrap_or_default();
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub struct ThreadPage {
    pub threads: Vec<Thread>,
    pub total: i64,
    pub pages: i64,
    pub per_page: i64,
}

pub const DEFAULT_THREADS_LIMIT: i64 = 50;

pub async fn load_tags(threads: &mut [Thread], db: impl PgExecutor<'_>) -> Result<(), CoreError> {
    let message_ids = threads
        .iter()
        .flat_map(|t| t.messages.iter().map(|m| m.message_id))
        .collect::<Vec<_>>();

    let mut tags = tags::list_for_messages(&message_ids, db).await?;

    for message in threads.iter_mut().flat_map(|t| t.messages.iter_mut()) {
        message.tags = tags.remove(&message.message_id).unwrap_or_default();
    }

    Ok(())
}
