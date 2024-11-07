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

#[test]
fn encode_and_decode_roundtrip() {
    let data = encode(1_700_000_000, "text/html; charset=utf-8", b"body").unwrap();

    assert_eq!(
        Some(CachedPage {
            expires_at: 1_700_000_000,
            content_type: "text/html; charset=utf-8".to_owned(),
            body: b"body".to_vec(),
        }),
        decode(data)
    );
}

#[test]
fn decode_rejects_garbage() {
    let mut wrong_version = encode(0, "text/html", b"body").unwrap();
    wrong_version[4] = VERSION + 1;

    let mut truncated = encode(0, "text/html", b"").unwrap();
    truncated.truncate(HEADER_LEN + 2);

    assert_eq!(None, decode(b"nope".to_vec()));
    assert_eq!(None, decode(b"XXXX\x01\0\0\0\0\0\0\0\0\0\0".to_vec()));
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
        PathBuf::from("/cache/blog/archive.d/_.page"),
        CacheKey::new(Site::Blog, "/archive", "_").unwrap().file_path(root)
    );
}

#[tokio::test]
async fn store_and_get() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let key = key("/all/", "_");

    assert_eq!(None, cache.get(&key).await);

    cache.store(&key, "text/html", b"page", None, cache.generation()).await;
    let page = cache.get(&key).await.unwrap();

    assert_eq!(0, page.expires_at);
    assert_eq!("text/html", page.content_type);
    assert_eq!(b"page".to_vec(), page.body);
}

#[tokio::test]
async fn expired_entries_are_ignored() {
    let dir = TempDir::new();
    let cache = PageCache::new(dir.0.clone());
    let expired = key("/expired", "_");
    let valid = key("/valid", "_");

    cache
        .store(&expired, "text/html", b"page", Some(Duration::ZERO), cache.generation())
        .await;
    cache
        .store(&valid, "text/html", b"page", Some(Duration::from_secs(600)), cache.generation())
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
    cache.store(&key, "text/html", b"stale", None, generation).await;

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
        cache.store(key, "text/html", b"page", None, cache.generation()).await;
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
    let blog = CacheKey::new(Site::Blog, "/archive", "_").unwrap();

    for key in [&forum, &blog] {
        cache.store(key, "text/html", b"page", None, cache.generation()).await;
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
