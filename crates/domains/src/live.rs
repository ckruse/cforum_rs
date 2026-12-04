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

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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
        revalidate: bool,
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

    ThreadRead {
        user_id: i64,
        forum_id: i64,
        thread_id: i64,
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
    online: Counter<i64>,
    connections: Counter<String>,
}

#[derive(Debug, Clone, Default)]
struct Counter<K>(Arc<Mutex<HashMap<K, usize>>>);

impl<K: Eq + Hash + Clone> Counter<K> {
    fn increment(&self, key: K) -> CounterGuard<K> {
        *lock(&self.0).entry(key.clone()).or_default() += 1;
        self.guard(key)
    }

    fn try_increment(&self, key: K, max: usize) -> Option<CounterGuard<K>> {
        let mut counts = lock(&self.0);
        let count = counts.get(&key).copied().unwrap_or(0);

        if count >= max {
            return None;
        }

        counts.insert(key.clone(), count + 1);
        drop(counts);

        Some(self.guard(key))
    }

    fn guard(&self, key: K) -> CounterGuard<K> {
        CounterGuard {
            key,
            counts: self.0.clone(),
        }
    }

    fn contains(&self, key: &K) -> bool {
        lock(&self.0).contains_key(key)
    }
}

#[derive(Debug)]
pub struct CounterGuard<K: Eq + Hash> {
    key: K,
    counts: Arc<Mutex<HashMap<K, usize>>>,
}

pub type PresenceGuard = CounterGuard<i64>;
pub type ConnectionGuard = CounterGuard<String>;

impl<K: Eq + Hash> Drop for CounterGuard<K> {
    fn drop(&mut self) {
        let mut counts = lock(&self.counts);

        if let Some(count) = counts.get_mut(&self.key) {
            *count = count.saturating_sub(1);

            if *count == 0 {
                counts.remove(&self.key);
            }
        }
    }
}

fn lock<K>(counts: &Mutex<HashMap<K, usize>>) -> MutexGuard<'_, HashMap<K, usize>> {
    counts.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for Live {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(CAPACITY);

        Self {
            sender,
            access_generation: Arc::new(AtomicU64::new(0)),
            online: Counter::default(),
            connections: Counter::default(),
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

    pub fn connect(&self, user_id: i64) -> PresenceGuard {
        self.online.increment(user_id)
    }

    pub fn try_connect_ip(&self, key: &str, max: usize) -> Option<ConnectionGuard> {
        self.connections.try_increment(key.to_owned(), max)
    }

    pub fn is_online(&self, user_id: i64) -> bool {
        self.online.contains(&user_id)
    }
}

impl LiveEvent {
    pub fn thread_changed(forum: &Forum, thread: &Thread) -> Self {
        LiveEvent::ThreadChanged {
            forum_id: forum.forum_id,
            thread_id: thread.thread_id,
            revalidate: false,
        }
    }
}
