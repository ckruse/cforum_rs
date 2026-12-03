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
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use jiff::Timestamp;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::sync::watch;

mod invalidation;
mod sweeper_job;

#[cfg(test)]
mod tests;

pub(crate) use invalidation::{ThreadPages, invalidate_thread_pages};
pub use sweeper_job::PageCacheSweeperJob;

const MAGIC: &[u8; 4] = b"CFPC";
const TMP_MAX_AGE: Duration = Duration::from_secs(60 * 60);
const VERSION: u8 = 2;
const ETAG_LEN: usize = 16;
const HEADER_LEN: usize = MAGIC.len() + 1 + 8 + 8 + 4 + ETAG_LEN + 2;

const SITE_ROOTS: [&str; 2] = ["forum", "blog"];
const RELEASE_MARKER: &str = ".release";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Site {
    Forum,
    Blog(i64),
}

impl Site {
    fn dir(self, root: &Path) -> PathBuf {
        match self {
            Site::Forum => root.join("forum"),
            Site::Blog(forum_id) => root.join("blog").join(forum_id.to_string()),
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
    let mut dir = site.dir(root);
    let segments = path.trim_start_matches('/').split('/').collect::<Vec<_>>();
    let (last, parents) = segments.split_last().unwrap_or((&"", &[]));

    for segment in parents {
        dir.push(segment);
    }

    let last = if last.is_empty() { "index" } else { last };
    dir.push(format!("{last}.d"));

    dir
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CachePolicy {
    pub ttl: Option<Duration>,
    pub max_age: Option<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageMeta {
    pub stored_at: i64,
    pub max_age: Option<u32>,
    pub etag: [u8; ETAG_LEN],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedPage {
    pub expires_at: i64,
    pub meta: PageMeta,
    pub content_type: String,
    pub body: Vec<u8>,
}

pub fn etag(body: &[u8]) -> [u8; ETAG_LEN] {
    let digest = Sha256::digest(body);
    let mut etag = [0; ETAG_LEN];
    etag.copy_from_slice(&digest[..ETAG_LEN]);

    etag
}

pub async fn current_release() -> io::Result<String> {
    let mut file = tokio::fs::File::open(std::env::current_exe()?).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 64 * 1024];

    loop {
        let read = file.read(&mut buf).await?;

        if read == 0 {
            break;
        }

        hasher.update(&buf[..read]);
    }

    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn encode(page: &CachedPage) -> Option<Vec<u8>> {
    let content_type_len = u16::try_from(page.content_type.len()).ok()?;
    let mut data = Vec::with_capacity(HEADER_LEN + page.content_type.len() + page.body.len());

    data.extend_from_slice(MAGIC);
    data.push(VERSION);
    data.extend_from_slice(&page.expires_at.to_le_bytes());
    data.extend_from_slice(&page.meta.stored_at.to_le_bytes());
    data.extend_from_slice(&page.meta.max_age.unwrap_or(0).to_le_bytes());
    data.extend_from_slice(&page.meta.etag);
    data.extend_from_slice(&content_type_len.to_le_bytes());
    data.extend_from_slice(page.content_type.as_bytes());
    data.extend_from_slice(&page.body);

    Some(data)
}

pub fn decode(mut data: Vec<u8>) -> Option<CachedPage> {
    if data.len() < HEADER_LEN || &data[..MAGIC.len()] != MAGIC || data[MAGIC.len()] != VERSION {
        return None;
    }

    let expires_at = i64::from_le_bytes(data[5..13].try_into().ok()?);
    let stored_at = i64::from_le_bytes(data[13..21].try_into().ok()?);
    let max_age = u32::from_le_bytes(data[21..25].try_into().ok()?);
    let etag = data[25..41].try_into().ok()?;
    let content_type_len = u16::from_le_bytes(data[41..43].try_into().ok()?) as usize;
    let body_start = HEADER_LEN + content_type_len;

    if data.len() < body_start {
        return None;
    }

    let content_type = std::str::from_utf8(&data[HEADER_LEN..body_start]).ok()?.to_owned();
    let body = data.split_off(body_start);

    let max_age = if max_age == 0 { None } else { Some(max_age) };

    Some(CachedPage {
        expires_at,
        meta: PageMeta {
            stored_at,
            max_age,
            etag,
        },
        content_type,
        body,
    })
}

fn now() -> i64 {
    Timestamp::now().as_second()
}

async fn remove_dir(dir: &Path) {
    match tokio::fs::remove_dir_all(dir).await {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(error = ?e, dir = %dir.display(), "could not invalidate page cache"),
    }
}

async fn read_dir(dir: &Path) -> Option<tokio::fs::ReadDir> {
    match tokio::fs::read_dir(dir).await {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,

        Err(e) => {
            tracing::warn!(error = ?e, dir = %dir.display(), "could not read page cache directory");
            None
        }
    }
}

async fn stale(path: &Path, now: i64) -> bool {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("page") => page_expired(path, now).await,
        Some("tmp") => tmp_abandoned(path).await,
        _ => false,
    }
}

async fn page_expired(path: &Path, now: i64) -> bool {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return false;
    };

    let mut header = [0; HEADER_LEN];

    if file.read_exact(&mut header).await.is_err() {
        return true;
    }

    match expires_at(&header) {
        Some(expires_at) => expires_at != 0 && expires_at <= now,
        None => true,
    }
}

fn expires_at(header: &[u8; HEADER_LEN]) -> Option<i64> {
    if &header[..MAGIC.len()] != MAGIC || header[MAGIC.len()] != VERSION {
        return None;
    }

    header[5..13].try_into().ok().map(i64::from_le_bytes)
}

async fn tmp_abandoned(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .and_then(|meta| meta.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > TMP_MAX_AGE))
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

    pub async fn store(
        &self,
        key: &CacheKey,
        content_type: &str,
        body: Vec<u8>,
        policy: CachePolicy,
        generation: u64,
    ) -> PageMeta {
        let stored_at = now();
        let expires_at = policy
            .ttl
            .map_or(0, |ttl| stored_at.saturating_add(ttl.as_secs() as i64));
        let max_age = policy
            .max_age
            .map(|age| u32::try_from(age.as_secs()).unwrap_or(u32::MAX));

        let page = CachedPage {
            expires_at,
            meta: PageMeta {
                stored_at,
                max_age,
                etag: etag(&body),
            },
            content_type: content_type.to_owned(),
            body,
        };

        let Some(data) = encode(&page) else {
            tracing::warn!(?key, "could not encode page cache entry");
            return page.meta;
        };

        if let Err(e) = self.write(key, &data, generation).await {
            tracing::warn!(error = ?e, ?key, "could not write page cache file");
        }

        page.meta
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

    pub(crate) async fn invalidate(&self, site: Site, paths: &[&str]) {
        self.generation.fetch_add(1, Ordering::SeqCst);

        for path in paths {
            if !valid_path(path) {
                tracing::warn!(path, "not invalidating invalid page cache path");
                continue;
            }

            remove_dir(&page_dir(&self.dir, site, path)).await;
        }
    }

    pub(crate) async fn invalidate_tree(&self, site: Site, path: &str) {
        self.generation.fetch_add(1, Ordering::SeqCst);

        let segments = path.trim_matches('/');

        if !valid_path(path) || segments.is_empty() {
            tracing::warn!(path, "not invalidating invalid page cache tree");
            return;
        }

        remove_dir(&site.dir(&self.dir).join(segments)).await;
    }

    pub(crate) async fn invalidate_site(&self, site: Site) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        remove_dir(&site.dir(&self.dir)).await;
    }

    pub async fn sweep(&self) {
        let now = now();
        let mut dirs = SITE_ROOTS.map(|name| self.dir.join(name)).to_vec();

        while let Some(dir) = dirs.pop() {
            let Some(mut entries) = read_dir(&dir).await else {
                continue;
            };

            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();

                match entry.file_type().await {
                    Ok(file_type) if file_type.is_dir() => dirs.push(path),

                    Ok(_) if stale(&path, now).await => {
                        let _ = tokio::fs::remove_file(&path).await;
                    }

                    _ => {}
                }
            }
        }

        let Some(mut entries) = read_dir(&self.dir).await else {
            return;
        };

        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.file_name().to_string_lossy().starts_with(".trash-") {
                remove_dir(&entry.path()).await;
            }
        }
    }

    pub(crate) async fn invalidate_all(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);

        for name in SITE_ROOTS {
            let dir = self.dir.join(name);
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

    pub async fn invalidate_on_release(&self, release: &str) {
        let marker = self.dir.join(RELEASE_MARKER);

        if tokio::fs::read_to_string(&marker)
            .await
            .is_ok_and(|stored| stored == release)
        {
            return;
        }

        tracing::info!(release, "new release, invalidated page cache");
        self.invalidate_all().await;

        let written = match tokio::fs::create_dir_all(&self.dir).await {
            Ok(()) => tokio::fs::write(&marker, release).await,
            Err(e) => Err(e),
        };

        if let Err(e) = written {
            tracing::warn!(error = ?e, file = %marker.display(), "could not write page cache release marker");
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
