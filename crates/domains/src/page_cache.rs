use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::watch;

#[cfg(test)]
mod tests;

const MAGIC: &[u8; 4] = b"CFPC";
const VERSION: u8 = 1;
const HEADER_LEN: usize = MAGIC.len() + 1 + 8 + 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Site {
    Forum,
    Blog,
}

impl Site {
    const ALL: [Site; 2] = [Site::Forum, Site::Blog];

    fn dir_name(self) -> &'static str {
        match self {
            Site::Forum => "forum",
            Site::Blog => "blog",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    site: Site,
    path: String,
    variant: String,
}

impl CacheKey {
    pub fn new(site: Site, path: &str, variant: &str) -> Option<Self> {
        if !valid_path(path) || !valid_variant(variant) {
            return None;
        }

        Some(Self {
            site,
            path: path.to_owned(),
            variant: variant.to_owned(),
        })
    }

    fn page_dir(&self, root: &Path) -> PathBuf {
        page_dir(root, self.site, &self.path)
    }

    fn file_path(&self, root: &Path) -> PathBuf {
        self.page_dir(root).join(format!("{}.page", self.variant))
    }
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.starts_with('.')
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn valid_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };

    if rest.is_empty() {
        return true;
    }

    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let mut segments = rest.split('/').peekable();

    while let Some(segment) = segments.next() {
        if !valid_segment(segment) {
            return false;
        }

        // `/a/index` would share its directory with `/a/`
        if segments.peek().is_none() && !path.ends_with('/') && segment == "index" {
            return false;
        }
    }

    true
}

fn valid_variant(variant: &str) -> bool {
    !variant.is_empty()
        && variant
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'=' | b'~' | b'_' | b'-'))
}

fn page_dir(root: &Path, site: Site, path: &str) -> PathBuf {
    let mut dir = root.join(site.dir_name());
    let segments = path.trim_start_matches('/').split('/').collect::<Vec<_>>();
    let (last, parents) = segments.split_last().unwrap_or((&"", &[]));

    for segment in parents {
        dir.push(segment);
    }

    let last = if last.is_empty() { "index" } else { last };
    dir.push(format!("{last}.d"));

    dir
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedPage {
    pub expires_at: i64,
    pub content_type: String,
    pub body: Vec<u8>,
}

pub fn encode(expires_at: i64, content_type: &str, body: &[u8]) -> Option<Vec<u8>> {
    let content_type_len = u16::try_from(content_type.len()).ok()?;
    let mut data = Vec::with_capacity(HEADER_LEN + content_type.len() + body.len());

    data.extend_from_slice(MAGIC);
    data.push(VERSION);
    data.extend_from_slice(&expires_at.to_le_bytes());
    data.extend_from_slice(&content_type_len.to_le_bytes());
    data.extend_from_slice(content_type.as_bytes());
    data.extend_from_slice(body);

    Some(data)
}

pub fn decode(mut data: Vec<u8>) -> Option<CachedPage> {
    if data.len() < HEADER_LEN || &data[..MAGIC.len()] != MAGIC || data[MAGIC.len()] != VERSION {
        return None;
    }

    let expires_at = i64::from_le_bytes(data[5..13].try_into().ok()?);
    let content_type_len = u16::from_le_bytes(data[13..15].try_into().ok()?) as usize;
    let body_start = HEADER_LEN + content_type_len;

    if data.len() < body_start {
        return None;
    }

    let content_type = std::str::from_utf8(&data[HEADER_LEN..body_start]).ok()?.to_owned();
    let body = data.split_off(body_start);

    Some(CachedPage {
        expires_at,
        content_type,
        body,
    })
}

fn now() -> i64 {
    Timestamp::now().as_second()
}

pub enum Slot<'a> {
    Leader(LeaderGuard<'a>),
    Follower(watch::Receiver<()>),
}

pub struct LeaderGuard<'a> {
    cache: &'a PageCache,
    key: CacheKey,
    _sender: watch::Sender<()>,
}

impl Drop for LeaderGuard<'_> {
    fn drop(&mut self) {
        self.cache
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}

#[derive(Debug)]
pub struct PageCache {
    dir: PathBuf,
    generation: AtomicU64,
    in_flight: Mutex<HashMap<CacheKey, watch::Receiver<()>>>,
}

impl PageCache {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            generation: AtomicU64::new(0),
            in_flight: Mutex::new(HashMap::new()),
        }
    }

    pub async fn get(&self, key: &CacheKey) -> Option<CachedPage> {
        let path = key.file_path(&self.dir);

        let data = match tokio::fs::read(&path).await {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,

            Err(e) => {
                tracing::warn!(error = ?e, path = %path.display(), "could not read page cache file");
                return None;
            }
        };

        let Some(page) = decode(data) else {
            tracing::warn!(path = %path.display(), "invalid page cache file");
            return None;
        };

        if page.expires_at != 0 && page.expires_at <= now() {
            return None;
        }

        Some(page)
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub async fn store(&self, key: &CacheKey, content_type: &str, body: &[u8], ttl: Option<Duration>, generation: u64) {
        let expires_at = ttl.map_or(0, |ttl| now().saturating_add(ttl.as_secs() as i64));

        let Some(data) = encode(expires_at, content_type, body) else {
            tracing::warn!(?key, "could not encode page cache entry");
            return;
        };

        if let Err(e) = self.write(key, &data, generation).await {
            tracing::warn!(error = ?e, ?key, "could not write page cache file");
        }
    }

    async fn write(&self, key: &CacheKey, data: &[u8], generation: u64) -> io::Result<()> {
        let dir = key.page_dir(&self.dir);
        tokio::fs::create_dir_all(&dir).await?;

        let tmp = dir.join(format!(".{}.{:016x}.tmp", key.variant, rand::random::<u64>()));
        tokio::fs::write(&tmp, data).await?;

        if self.generation() != generation {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Ok(());
        }

        let path = key.file_path(&self.dir);

        if let Err(e) = tokio::fs::rename(&tmp, &path).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }

        // an invalidation may have happened between the check and the rename
        if self.generation() != generation {
            let _ = tokio::fs::remove_file(&path).await;
        }

        Ok(())
    }

    pub async fn invalidate(&self, site: Site, paths: &[&str]) {
        self.generation.fetch_add(1, Ordering::SeqCst);

        for path in paths {
            if !valid_path(path) {
                tracing::warn!(path, "not invalidating invalid page cache path");
                continue;
            }

            let dir = page_dir(&self.dir, site, path);

            match tokio::fs::remove_dir_all(&dir).await {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => tracing::warn!(error = ?e, dir = %dir.display(), "could not invalidate page cache"),
            }
        }
    }

    pub async fn invalidate_all(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);

        for site in Site::ALL {
            let dir = self.dir.join(site.dir_name());
            let trash = self
                .dir
                .join(format!(".trash-{}-{:016x}", now(), rand::random::<u64>()));

            match tokio::fs::rename(&dir, &trash).await {
                Ok(()) => {
                    tokio::spawn(async move {
                        if let Err(e) = tokio::fs::remove_dir_all(&trash).await {
                            tracing::warn!(error = ?e, dir = %trash.display(), "could not remove page cache trash");
                        }
                    });
                }

                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => tracing::warn!(error = ?e, dir = %dir.display(), "could not invalidate page cache"),
            }
        }
    }

    pub fn acquire(&self, key: &CacheKey) -> Slot<'_> {
        let mut in_flight = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());

        if let Some(receiver) = in_flight.get(key) {
            return Slot::Follower(receiver.clone());
        }

        let (sender, receiver) = watch::channel(());
        in_flight.insert(key.clone(), receiver);

        Slot::Leader(LeaderGuard {
            cache: self,
            key: key.clone(),
            _sender: sender,
        })
    }
}
