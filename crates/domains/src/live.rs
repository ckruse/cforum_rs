use std::sync::Arc;

use tokio::sync::broadcast;

use crate::forums::Forum;
use crate::threads::Thread;

const CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveEvent {
    MessageCreated {
        forum_id: i64,
        thread_id: i64,
        message_id: i64,
        new_thread: bool,
    },

    ThreadChanged {
        forum_id: i64,
        thread_id: i64,
    },

    MessageScored {
        forum_id: i64,
        thread_id: i64,
        message_id: i64,
        upvotes: i64,
        downvotes: i64,
    },

    NotificationCreated {
        user_id: i64,
        subject: String,
        path: String,
    },

    PrivMessageCreated {
        user_id: i64,
        sender: String,
        subject: String,
        path: String,
    },

    CountsChanged {
        user_id: i64,
    },

    UnreadChanged {
        forum_id: i64,
    },

    AccessChanged(Affected),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Affected {
    Everyone,
    Users(Vec<i64>),
}

#[derive(Debug, Clone)]
pub struct Live(broadcast::Sender<Arc<LiveEvent>>);

impl Default for Live {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(CAPACITY);
        Self(sender)
    }
}

impl Live {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn publish(&self, event: LiveEvent) {
        let _ = self.0.send(Arc::new(event));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<LiveEvent>> {
        self.0.subscribe()
    }
}

impl LiveEvent {
    pub fn thread_changed(forum: &Forum, thread: &Thread) -> Self {
        LiveEvent::ThreadChanged {
            forum_id: forum.forum_id,
            thread_id: thread.thread_id,
        }
    }
}
