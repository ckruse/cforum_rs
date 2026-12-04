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

use cf_domains::effects::Effects;
use cf_domains::page_cache::{CacheKey, CachePolicy, PageCache, Site};
use cf_fixtures::{ForumBuilder, MessageBuilder, MessageTagBuilder, TagBuilder, ThreadBuilder};
use jiff::civil::date;
use sqlx::PgPool;

async fn cached(cache: &PageCache, site: Site, path: &str) -> bool {
    let key = CacheKey::new(site, path, "_").unwrap();
    cache.get(&key).await.is_some()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn thread_changes_invalidate_only_affected_pages(db: PgPool) {
    let state = cf_fixtures::app_state(db.clone()).await;
    let forum = ForumBuilder::new().slug("self").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2023/nov/23/thread")
        .archived(true)
        .created_at(date(2023, 11, 23).at(12, 0, 0, 0))
        .create(&db)
        .await;
    let message = MessageBuilder::new().thread(&thread).create(&db).await;
    let css = TagBuilder::new().slug("css").create(&db).await;
    MessageTagBuilder::new().message(&message).tag(&css).create(&db).await;

    let affected = [
        "/",
        "/self/",
        "/all/",
        "/self/2023/nov",
        "/self/2023/nov/23/thread/1",
        "/all/2023/nov/23/thread/1",
        "/tags/css",
    ];
    let unaffected = ["/self/2023/nov/23/other/2", "/tags/html", "/self/2022/dec"];

    for path in affected.iter().chain(&unaffected) {
        let key = CacheKey::new(Site::Forum, path, "_").unwrap();
        state
            .page_cache
            .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), state.page_cache.generation())
            .await;
    }

    Effects::new().thread_changed(&forum, &thread, &[]).apply(&state).await;

    for path in affected {
        assert!(!cached(&state.page_cache, Site::Forum, path).await, "{path} should be invalidated");
    }

    for path in unaffected {
        assert!(cached(&state.page_cache, Site::Forum, path).await, "{path} should stay cached");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn archived_thread_invalidates_month_in_forum_time_zone(db: PgPool) {
    let state = cf_fixtures::app_state(db.clone()).await;
    let forum = ForumBuilder::new().slug("self").create(&db).await;
    let thread = ThreadBuilder::new()
        .forum(&forum)
        .slug("/2026/jan/1/thread")
        .archived(true)
        .created_at(date(2025, 12, 31).at(23, 30, 0, 0))
        .create(&db)
        .await;

    let key = CacheKey::new(Site::Forum, "/self/2026/jan", "_").unwrap();
    state
        .page_cache
        .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), state.page_cache.generation())
        .await;

    Effects::new().thread_changed(&forum, &thread, &[]).apply(&state).await;

    assert!(!cached(&state.page_cache, Site::Forum, "/self/2026/jan").await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn blog_thread_changes_invalidate_the_whole_blog(db: PgPool) {
    let state = cf_fixtures::app_state(db.clone()).await;
    let blog = ForumBuilder::new()
        .slug("weblog")
        .host("blog.localhost")
        .create(&db)
        .await;
    let other = ForumBuilder::new()
        .slug("other")
        .host("other.localhost")
        .create(&db)
        .await;
    let thread = ThreadBuilder::new()
        .forum(&blog)
        .slug("/2023/nov/23/article")
        .create(&db)
        .await;

    let pages = [
        (Site::Blog(blog.forum_id), "/"),
        (Site::Blog(blog.forum_id), "/2022/dec/01/older"),
        (Site::Blog(other.forum_id), "/"),
    ];

    for (site, path) in pages {
        let key = CacheKey::new(site, path, "_").unwrap();
        state
            .page_cache
            .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), state.page_cache.generation())
            .await;
    }

    Effects::new().thread_changed(&blog, &thread, &[]).apply(&state).await;

    assert!(!cached(&state.page_cache, Site::Blog(blog.forum_id), "/").await);
    assert!(!cached(&state.page_cache, Site::Blog(blog.forum_id), "/2022/dec/01/older").await);
    assert!(cached(&state.page_cache, Site::Blog(other.forum_id), "/").await);
}
