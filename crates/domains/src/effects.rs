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

use crate::AppState;
use crate::forums::Forum;
use crate::live::{Affected, LiveEvent, UserNotification};
use crate::page_cache::{self, Site, ThreadPages};
use crate::tags::Tag;
use crate::threads::Thread;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
struct ThreadTouch {
    pages: ThreadPages,
    announce: bool,
    revalidate: bool,
}

#[must_use = "effects must be applied after the transaction committed"]
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Effects {
    threads: Vec<ThreadTouch>,
    pages: Vec<(Site, String)>,
    all_pages: bool,
    users: Vec<i64>,
    counts: Vec<i64>,
    unread: Vec<i64>,
    access: Option<Affected>,
    events: Vec<LiveEvent>,
    notifications: Vec<UserNotification>,
}

fn push_unique<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

fn merge_access(current: Option<Affected>, new: Affected) -> Affected {
    match (current, new) {
        (Some(Affected::Everyone), _) | (_, Affected::Everyone) => Affected::Everyone,
        (Some(Affected::Users(mut ids)), Affected::Users(new_ids)) => {
            for id in new_ids {
                push_unique(&mut ids, id);
            }
            Affected::Users(ids)
        }
        (None, new) => new,
    }
}

impl Effects {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    fn touch_thread(mut self, pages: ThreadPages, announce: bool, revalidate: bool) -> Self {
        match self.threads.iter_mut().find(|touch| touch.pages.same_thread(&pages)) {
            Some(touch) => {
                touch.pages.merge(pages);
                touch.announce |= announce;
                touch.revalidate |= revalidate;
            }
            None => self.threads.push(ThreadTouch {
                pages,
                announce,
                revalidate,
            }),
        }

        self
    }

    pub fn thread_changed(self, forum: &Forum, thread: &Thread, removed_tags: &[Tag]) -> Self {
        self.touch_thread(ThreadPages::new(forum, thread, removed_tags), true, false)
    }

    pub fn thread_visibility_changed(self, forum: &Forum, thread: &Thread, removed_tags: &[Tag]) -> Self {
        self.touch_thread(ThreadPages::new(forum, thread, removed_tags), true, true)
    }

    pub fn message_created(self, forum: &Forum, thread: &Thread, message_id: i64, new_thread: bool) -> Self {
        let event = LiveEvent::MessageCreated {
            forum_id: forum.forum_id,
            thread_id: thread.thread_id,
            message_id,
            new_thread,
        };

        self.touch_thread(ThreadPages::new(forum, thread, &[]), false, false)
            .notify(event)
    }

    pub fn message_scored(self, forum: &Forum, thread: &Thread, message_id: i64, upvotes: i64, downvotes: i64) -> Self {
        self.touch_thread(ThreadPages::new(forum, thread, &[]), false, false)
            .notify(LiveEvent::MessageScored {
                forum_id: forum.forum_id,
                thread_id: thread.thread_id,
                message_id,
                upvotes,
                downvotes,
            })
    }

    pub fn thread_read(self, user_id: i64, thread: &Thread) -> Self {
        self.notify(LiveEvent::ThreadRead {
            user_id,
            forum_id: thread.forum_id,
            thread_id: thread.thread_id,
        })
    }

    pub fn user_changed(mut self, user_id: i64) -> Self {
        push_unique(&mut self.users, user_id);
        self
    }

    pub fn counts_changed(mut self, user_id: i64) -> Self {
        push_unique(&mut self.counts, user_id);
        self
    }

    pub fn unread_changed(mut self, forum_id: i64) -> Self {
        push_unique(&mut self.unread, forum_id);
        self
    }

    pub fn counts_changed_for(self, user_ids: impl IntoIterator<Item = i64>) -> Self {
        user_ids.into_iter().fold(self, Self::counts_changed)
    }

    pub fn access_changed(mut self, affected: Affected) -> Self {
        self.access = Some(merge_access(self.access.take(), affected));
        self
    }

    pub fn page(mut self, site: Site, path: impl Into<String>) -> Self {
        push_unique(&mut self.pages, (site, path.into()));
        self
    }

    pub fn all_pages(mut self) -> Self {
        self.all_pages = true;
        self
    }

    pub fn notification(mut self, user_id: i64, subject: impl Into<String>, path: impl Into<String>) -> Self {
        self.notifications.push(UserNotification {
            user_id,
            subject: subject.into(),
            path: path.into(),
        });
        self
    }

    pub fn notify(mut self, event: LiveEvent) -> Self {
        push_unique(&mut self.events, event);
        self
    }

    pub fn merge(self, other: Effects) -> Self {
        let Effects {
            threads,
            pages,
            all_pages,
            users,
            counts,
            unread,
            access,
            events,
            notifications,
        } = other;

        let mut this = threads
            .into_iter()
            .fold(self, |this, touch| this.touch_thread(touch.pages, touch.announce, touch.revalidate));

        for page in pages {
            push_unique(&mut this.pages, page);
        }

        this.all_pages |= all_pages;
        this = users.into_iter().fold(this, Self::user_changed);
        this = counts.into_iter().fold(this, Self::counts_changed);
        this = unread.into_iter().fold(this, Self::unread_changed);

        if let Some(access) = access {
            this = this.access_changed(access);
        }

        this.notifications.extend(notifications);
        events.into_iter().fold(this, Self::notify)
    }

    pub async fn apply(self, state: &AppState) {
        let mut all_pages = self.all_pages;

        if !all_pages {
            for touch in &self.threads {
                if let Err(error) = page_cache::invalidate_thread_pages(state, &touch.pages).await {
                    tracing::warn!(
                        thread_id = touch.pages.thread_id,
                        ?error,
                        "could not invalidate thread pages, invalidating everything"
                    );

                    all_pages = true;
                    break;
                }
            }
        }

        if all_pages {
            state.page_cache.invalidate_all().await;
        } else {
            for (site, path) in &self.pages {
                state.page_cache.invalidate(*site, &[path.as_str()]).await;
            }
        }

        let on_this_day_touched = match state.on_this_day.get(&()).await {
            Some(on_this_day) => self
                .threads
                .iter()
                .any(|touch| on_this_day.contains(touch.pages.thread_id)),
            None => false,
        };

        if all_pages || on_this_day_touched {
            state.on_this_day.invalidate(&()).await;
        }

        let mut users = self.users;

        if let Some(Affected::Users(ids)) = &self.access {
            for id in ids {
                push_unique(&mut users, *id);
            }
        }

        for user_id in &users {
            state.users.invalidate(user_id).await;
        }

        for touch in self.threads.iter().filter(|touch| touch.announce) {
            state.live.publish(LiveEvent::ThreadChanged {
                forum_id: touch.pages.forum_id,
                thread_id: touch.pages.thread_id,
                revalidate: touch.revalidate,
            });
        }

        for event in self.events {
            state.live.publish(event);
        }

        for forum_id in self.unread {
            state.live.publish(LiveEvent::UnreadChanged { forum_id });
        }

        if !self.notifications.is_empty() {
            state
                .live
                .publish(LiveEvent::NotificationsCreated(self.notifications.into()));
        }

        if !self.counts.is_empty() {
            state.live.publish(LiveEvent::CountsChanged(self.counts.into()));
        }

        if let Some(affected) = self.access {
            state.live.access_changed(affected);
        }
    }
}
