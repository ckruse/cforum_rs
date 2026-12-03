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

use pretty_assertions::assert_eq;

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("cf-page-cache-{:016x}", rand::random::<u64>())))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn key(path: &str, variant: &str) -> CacheKey {
    CacheKey::new(Site::Forum, path, variant).unwrap()
}

fn page(max_age: Option<u32>, body: &[u8]) -> CachedPage {
    CachedPage {
        expires_at: 1_700_000_000,
        meta: PageMeta {
            stored_at: 1_699_999_000,
            max_age,
            etag: etag(body),
        },
        content_type: "text/html; charset=utf-8".to_owned(),
        body: body.to_vec(),
    }
}

#[test]
fn encode_and_decode_roundtrip() {
    for max_age in [None, Some(86_400)] {
        let page = page(max_age, b"body");
        let data = encode(&page).unwrap();

        assert_eq!(Some(page), decode(data));
    }
}

#[test]
fn decode_rejects_garbage() {
    let mut wrong_version = encode(&page(None, b"body")).unwrap();
    wrong_version[4] = VERSION + 1;

    let mut truncated = encode(&page(None, b"")).unwrap();
    truncated.truncate(HEADER_LEN + 2);

    let mut garbage = b"XXXX".to_vec();
    garbage.push(VERSION);
    garbage.resize(HEADER_LEN, 0);

    assert_eq!(None, decode(b"nope".to_vec()));
    assert_eq!(None, decode(garbage));
    assert_eq!(None, decode(wrong_version));
    assert_eq!(None, decode(truncated));
}

#[test]
fn key_validates_path_and_variant() {
    let cases = [
        ("/", "_", true),
        ("/all/", "_", true),
        ("/all/2023/nov/15/some-slug_1.x/42", "rm=thread", true),
        ("/all/", "order=newest-first~p=3", true),
        ("all/", "_", false),
        ("/all//", "_", false),
        ("/all/../etc", "_", false),
        ("/all/./x", "_", false),
        ("/all/.hidden", "_", false),
        ("/all/%2F", "_", false),
        ("/all/a b", "_", false),
        ("/all/index", "_", false),
        ("/all/index/", "_", true),
        ("/all/", "", false),
        ("/all/", "../x", false),
        ("/all/", "a/b", false),
    ];

    for (path, variant, valid) in cases {
        assert_eq!(valid, CacheKey::new(Site::Forum, path, variant).is_some(), "{path} {variant}");
    }
}

#[test]
fn key_maps_to_file_path() {
    let root = Path::new("/cache");

    let cases = [
        ("/", "_", "/cache/forum/index.d/_.page"),
        ("/all/", "p=2", "/cache/forum/all/index.d/p=2.page"),
        ("/all/unanswered", "_", "/cache/forum/all/unanswered.d/_.page"),
        ("/all/2023/nov/15/slug/42", "rm=thread", "/cache/forum/all/2023/nov/15/slug/42.d/rm=thread.page"),
    ];

    for (path, variant, expected) in cases {
        assert_eq!(PathBuf::from(expected), key(path, variant).file_path(root));
    }

    assert_eq!(
        PathBuf::from("/cache/blog/1/archive.d/_.page"),
        CacheKey::new(Site::Blog(1), "/archive", "_").unwrap().file_path(root)
    );
}

#[tokio::test]
async fn store_and_get() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let key = key("/all/", "_");

    assert_eq!(None, cache.get(&key).await);

    let policy = CachePolicy {
        ttl: None,
        max_age: Some(Duration::from_secs(86_400)),
    };

    let meta = cache
        .store(&key, "text/html", b"page".to_vec(), policy, cache.generation())
        .await;
    let page = cache.get(&key).await.unwrap();

    assert_eq!(0, page.expires_at);
    assert_eq!(meta, page.meta);
    assert_eq!(Some(86_400), page.meta.max_age);
    assert_eq!(etag(b"page"), page.meta.etag);
    assert_eq!("text/html", page.content_type);
    assert_eq!(b"page".to_vec(), page.body);
}

#[tokio::test]
async fn expired_entries_are_ignored() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let expired = key("/expired", "_");
    let valid = key("/valid", "_");

    let expired_policy = CachePolicy {
        ttl: Some(Duration::ZERO),
        max_age: None,
    };

    let valid_policy = CachePolicy {
        ttl: Some(Duration::from_secs(600)),
        max_age: None,
    };

    cache
        .store(&expired, "text/html", b"page".to_vec(), expired_policy, cache.generation())
        .await;
    cache
        .store(&valid, "text/html", b"page".to_vec(), valid_policy, cache.generation())
        .await;

    assert_eq!(None, cache.get(&expired).await);
    assert!(cache.get(&valid).await.is_some());
}

#[tokio::test]
async fn store_discards_entry_after_invalidation() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let key = key("/all/", "_");

    let generation = cache.generation();
    cache.invalidate(Site::Forum, &["/all/"]).await;
    cache
        .store(&key, "text/html", b"stale".to_vec(), CachePolicy::default(), generation)
        .await;

    assert_eq!(None, cache.get(&key).await);
}

#[tokio::test]
async fn invalidate_removes_all_variants() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let plain = key("/all/", "_");
    let paged = key("/all/", "order=ascending~p=2");
    let other = key("/all/unanswered", "_");

    for key in [&plain, &paged, &other] {
        cache
            .store(key, "text/html", b"page".to_vec(), CachePolicy::default(), cache.generation())
            .await;
    }

    cache.invalidate(Site::Forum, &["/all/", "/does/not/exist"]).await;

    assert_eq!(None, cache.get(&plain).await);
    assert_eq!(None, cache.get(&paged).await);
    assert!(cache.get(&other).await.is_some());
}

#[tokio::test]
async fn invalidate_all_removes_everything() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let forum = key("/all/", "_");
    let blog = CacheKey::new(Site::Blog(1), "/archive", "_").unwrap();

    for key in [&forum, &blog] {
        cache
            .store(key, "text/html", b"page".to_vec(), CachePolicy::default(), cache.generation())
            .await;
    }

    cache.invalidate_all().await;

    assert_eq!(None, cache.get(&forum).await);
    assert_eq!(None, cache.get(&blog).await);
}

#[tokio::test]
async fn acquire_coalesces_concurrent_renders() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let key = key("/all/", "_");

    let Slot::Leader(guard) = cache.acquire(&key) else {
        panic!("first acquire should lead");
    };

    let Slot::Follower(mut follower) = cache.acquire(&key) else {
        panic!("second acquire should follow");
    };

    assert!(matches!(cache.acquire(&self::key("/other", "_")), Slot::Leader(_)));

    drop(guard);

    assert!(follower.changed().await.is_err());
    assert!(matches!(cache.acquire(&key), Slot::Leader(_)));
}

#[tokio::test]
async fn invalidate_tree_removes_pages_below_the_path() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let message = key("/self/2023/nov/23/thread/1", "_");
    let answer = key("/self/2023/nov/23/thread/2", "rm=nested");
    let other = key("/self/2023/nov/23/other/3", "_");
    let month = key("/self/2023/nov", "_");

    for key in [&message, &answer, &other, &month] {
        cache
            .store(key, "text/html", b"page".to_vec(), CachePolicy::default(), cache.generation())
            .await;
    }

    cache.invalidate_tree(Site::Forum, "/self/2023/nov/23/thread").await;

    assert_eq!(None, cache.get(&message).await);
    assert_eq!(None, cache.get(&answer).await);
    assert!(cache.get(&other).await.is_some());
    assert!(cache.get(&month).await.is_some());
}

#[tokio::test]
async fn sweep_removes_expired_pages() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let expired = key("/self/2023/nov/23/thread/1", "_");
    let valid = key("/self/2023/nov/23/thread/2", "_");

    let expired_policy = CachePolicy {
        ttl: Some(Duration::ZERO),
        max_age: None,
    };

    cache
        .store(&expired, "text/html", b"page".to_vec(), expired_policy, cache.generation())
        .await;
    cache
        .store(&valid, "text/html", b"page".to_vec(), CachePolicy::default(), cache.generation())
        .await;

    cache.sweep().await;

    assert!(!expired.file_path(&dir.0).exists());
    assert!(valid.file_path(&dir.0).exists());
}

#[tokio::test]
async fn new_release_invalidates_cache() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let key = key("/all/", "_");

    cache
        .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), cache.generation())
        .await;

    cache.invalidate_on_release("a").await;

    assert_eq!(None, cache.get(&key).await);
    assert_eq!("a", std::fs::read_to_string(dir.0.join(RELEASE_MARKER)).unwrap());
}

#[tokio::test]
async fn same_release_keeps_cache() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let key = key("/all/", "_");

    cache.invalidate_on_release("a").await;
    cache
        .store(&key, "text/html", b"page".to_vec(), CachePolicy::default(), cache.generation())
        .await;

    cache.invalidate_on_release("a").await;

    assert!(cache.get(&key).await.is_some());
}
