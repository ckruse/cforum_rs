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

use std::sync::Arc;

use cf_domains::effects::Effects;
use cf_domains::live::{Affected, LiveEvent};
use cf_domains::page_cache::{CacheKey, CachePolicy, PageCache, Site};
use cf_fixtures::{ForumBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;
use tokio::sync::broadcast::Receiver;

async fn store(cache: &PageCache, path: &str) {
    let key = CacheKey::new(Site::Forum, path, "_").unwrap();
    cache
        .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), cache.generation())
        .await;
}

async fn cached(cache: &PageCache, path: &str) -> bool {
    let key = CacheKey::new(Site::Forum, path, "_").unwrap();
    cache.get(&key).await.is_some()
}

fn received(rx: &mut Receiver<Arc<LiveEvent>>) -> Vec<LiveEvent> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .map(|event| (*event).clone())
        .collect()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn applies_caches_before_events_in_fixed_order(db: PgPool) {
    let state = cf_fixtures::app_state(db.clone()).await;
    let forum = ForumBuilder::new().slug("self").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2025/nov/23/thread")
        .create(&db)
        .await;

    store(&state.page_cache, "/self/").await;
    store(&state.page_cache, "/tags").await;
    store(&state.page_cache, "/other").await;

    let mut rx = state.live.subscribe();

    Effects::new()
        .access_changed(Affected::Users(vec![3]))
        .counts_changed(2)
        .message_scored(&forum, &thread, 7, 1, 0)
        .thread_changed(&forum, &thread, &[])
        .thread_visibility_changed(&forum, &thread, &[])
        .apply(&state)
        .await;

    assert!(!cached(&state.page_cache, "/self/").await);
    assert!(!cached(&state.page_cache, "/tags").await);
    assert!(cached(&state.page_cache, "/other").await);

    assert_eq!(
        received(&mut rx),
        vec![
            LiveEvent::ThreadChanged {
                forum_id: forum.forum_id,
                thread_id: thread.thread_id,
                revalidate: true,
            },
            LiveEvent::MessageScored {
                forum_id: forum.forum_id,
                thread_id: thread.thread_id,
                message_id: 7,
                upvotes: 1,
                downvotes: 0,
            },
            LiveEvent::CountsChanged(vec![2].into()),
            LiveEvent::AccessChanged {
                affected: Affected::Users(vec![3]),
                generation: 1,
            },
        ]
    );
    assert_eq!(state.live.access_generation(), 1);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn message_created_replaces_thread_changed(db: PgPool) {
    let state = cf_fixtures::app_state(db.clone()).await;
    let forum = ForumBuilder::new().slug("self").create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;

    store(&state.page_cache, "/self/").await;

    let mut rx = state.live.subscribe();

    Effects::new()
        .message_created(&forum, &thread, 5, true)
        .apply(&state)
        .await;

    assert!(!cached(&state.page_cache, "/self/").await);
    assert_eq!(
        received(&mut rx),
        vec![LiveEvent::MessageCreated {
            forum_id: forum.forum_id,
            thread_id: thread.thread_id,
            message_id: 5,
            new_thread: true,
        }]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn falls_back_to_invalidating_everything_when_thread_lookup_fails(db: PgPool) {
    let state = cf_fixtures::app_state(db.clone()).await;
    let forum = ForumBuilder::new().slug("self").create(&db).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&db).await;

    store(&state.page_cache, "/unrelated").await;
    db.close().await;

    let mut rx = state.live.subscribe();

    Effects::new().thread_changed(&forum, &thread, &[]).apply(&state).await;

    assert!(!cached(&state.page_cache, "/unrelated").await);
    assert_eq!(
        received(&mut rx),
        vec![LiveEvent::ThreadChanged {
            forum_id: forum.forum_id,
            thread_id: thread.thread_id,
            revalidate: false,
        }]
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn large_fan_outs_publish_one_event_per_kind(db: PgPool) {
    let state = cf_fixtures::app_state(db).await;
    let mut rx = state.live.subscribe();

    (1..=1000)
        .fold(Effects::new(), |effects, user_id| {
            effects
                .notification(user_id, "Neue Antwort", format!("/n/{user_id}"))
                .counts_changed(user_id)
        })
        .apply(&state)
        .await;

    let events = received(&mut rx);
    assert_eq!(2, events.len());

    let [
        LiveEvent::NotificationsCreated(notifications),
        LiveEvent::CountsChanged(counts),
    ] = events.as_slice()
    else {
        panic!("unexpected events {events:?}");
    };

    assert_eq!(1000, notifications.len());
    assert_eq!(1000, counts.len());
}
