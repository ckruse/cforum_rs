use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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

    NotificationsCreated(Arc<[UserNotification]>),

    PrivMessageCreated {
        user_id: i64,
        sender: String,
        subject: String,
        path: String,
    },

    CountsChanged(Arc<[i64]>),

    UnreadChanged {
        forum_id: i64,
    },

    AccessChanged {
        affected: Affected,
        generation: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserNotification {
    pub user_id: i64,
    pub subject: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Affected {
    Everyone,
    Users(Vec<i64>),
}

#[derive(Debug, Clone)]
pub struct Live {
    sender: broadcast::Sender<Arc<LiveEvent>>,
    access_generation: Arc<AtomicU64>,
}

impl Default for Live {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(CAPACITY);

        Self {
            sender,
            access_generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl Live {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn publish(&self, event: LiveEvent) {
        let _ = self.sender.send(Arc::new(event));
    }

    pub(crate) fn access_changed(&self, affected: Affected) {
        let generation = self.access_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.publish(LiveEvent::AccessChanged { affected, generation });
    }

    pub fn access_generation(&self) -> u64 {
        self.access_generation.load(Ordering::SeqCst)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<LiveEvent>> {
        self.sender.subscribe()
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
