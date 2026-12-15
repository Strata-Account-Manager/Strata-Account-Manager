//! Lightweight disk-backed ephemeral media cache with automatic TTL and unreferenced eviction.
//!
//! Stores client-side fetched avatar headshots and experience icons strictly inside a temporary
//! local cache folder (`SAMData/cache/<bucket>/`) and evicts stale or removed entries silently.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Skip in-flight `.tmp` files during orphan cleanup so atomic writes are never raced.
//! - 1.0.0 (2026-12-15): Initial MediaCacheStore with atomic index persistence, byte cap, and silent GC eviction.

use crate::error::{SamError, SamResult};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Maximum single cached image size (512 KiB).
pub const MAX_CACHED_IMAGE_BYTES: usize = 512 * 1024;
/// Default total disk cap per media cache bucket (15 MiB).
pub const DEFAULT_MEDIA_CACHE_MAX_BYTES: u64 = 15 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntryMeta {
    filename: String,
    mime: String,
    fetched_at_utc: DateTime<Utc>,
    size_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct MediaCacheIndex {
    entries: BTreeMap<String, CacheEntryMeta>,
}

/// Result returned when evicting stale, unreferenced, or over-quota cached files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MediaEvictionReport {
    /// Number of indexed cache files removed.
    pub evicted_entries: usize,
    /// Number of orphaned files on disk removed.
    pub removed_orphans: usize,
    /// Total remaining bytes across retained entries.
    pub remaining_bytes: u64,
}

/// Manages a bounded local directory of ephemeral cached thumbnails (`avatars/` or `experiences/`).
pub struct MediaCacheStore {
    bucket_dir: PathBuf,
    index_path: PathBuf,
}

impl MediaCacheStore {
    /// Creates a cache store rooted at `bucket_dir`.
    pub fn new(bucket_dir: impl Into<PathBuf>) -> Self {
        let dir = bucket_dir.into();
        let index_path = dir.join("index.json");
        Self {
            bucket_dir: dir,
            index_path,
        }
    }

    /// Reads a cached image as a `data:<mime>;base64,...` URI if present and within `ttl_secs`.
    pub fn get_fresh_data_uri(&self, key: &str, ttl_secs: i64) -> Option<String> {
        let idx = self.load_index();
        let meta = idx.entries.get(key)?;
        let age = (Utc::now() - meta.fetched_at_utc).num_seconds();
        if age > ttl_secs.max(60) {
            return None;
        }
        let path = self.bucket_dir.join(&meta.filename);
        let bytes = fs::read(path).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_CACHED_IMAGE_BYTES {
            return None;
        }
        Some(format!("data:{};base64,{}", meta.mime, STANDARD.encode(&bytes)))
    }

    /// Reads a cached image even if expired (used as offline fallback while silent refresh runs).
    pub fn get_any_data_uri(&self, key: &str) -> Option<String> {
        let idx = self.load_index();
        let meta = idx.entries.get(key)?;
        let path = self.bucket_dir.join(&meta.filename);
        let bytes = fs::read(path).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_CACHED_IMAGE_BYTES {
            return None;
        }
        Some(format!("data:{};base64,{}", meta.mime, STANDARD.encode(&bytes)))
    }

    /// Atomically writes validated image bytes into the bucket and returns its data URI.
    pub fn put_image(&self, key: &str, bytes: &[u8]) -> SamResult<String> {
        if bytes.is_empty() || bytes.len() > MAX_CACHED_IMAGE_BYTES {
            return Err(SamError::invalid_input(
                "Media thumbnail payload is empty or exceeds size cap",
            ));
        }
        let (mime, ext) = detect_image_mime(bytes)
            .ok_or_else(|| SamError::invalid_input("Unsupported thumbnail image format"))?;

        fs::create_dir_all(&self.bucket_dir)?;
        let safe_key = sanitize_key(key);
        let filename = format!("{safe_key}.{ext}");
        let target = self.bucket_dir.join(&filename);
        write_bytes_atomic(&target, bytes)?;

        let mut idx = self.load_index();
        if let Some(old) = idx.entries.get(key)
            && old.filename != filename
        {
            let _ = fs::remove_file(self.bucket_dir.join(&old.filename));
        }
        idx.entries.insert(
            key.to_owned(),
            CacheEntryMeta {
                filename,
                mime: mime.to_owned(),
                fetched_at_utc: Utc::now(),
                size_bytes: bytes.len() as u64,
            },
        );
        self.save_index(&idx)?;
        Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
    }

    /// Removes entries missing from `active_keys` (when provided), older than `ttl_secs`,
    /// over `max_bytes`, and any unindexed orphan files on disk.
    pub fn evict_stale_and_unreferenced(
        &self,
        active_keys: Option<&HashSet<String>>,
        ttl_secs: i64,
        max_bytes: u64,
    ) -> MediaEvictionReport {
        if !self.bucket_dir.is_dir() {
            return MediaEvictionReport::default();
        }
        let mut idx = self.load_index();
        let now = Utc::now();
        let mut evicted_entries = 0usize;

        let remove_keys: Vec<String> = idx
            .entries
            .iter()
            .filter(|(k, meta)| {
                let unreferenced = active_keys.is_some_and(|set| !set.contains(k.as_str()));
                let expired = (now - meta.fetched_at_utc).num_seconds() > ttl_secs.max(60);
                let missing_file = !self.bucket_dir.join(&meta.filename).is_file();
                unreferenced || expired || missing_file
            })
            .map(|(k, _)| k.clone())
            .collect();

        for k in remove_keys {
            if let Some(meta) = idx.entries.remove(&k) {
                let _ = fs::remove_file(self.bucket_dir.join(&meta.filename));
                evicted_entries += 1;
            }
        }

        let cap = max_bytes.max(1024 * 1024);
        let mut total_bytes: u64 = idx.entries.values().map(|m| m.size_bytes).sum();
        if total_bytes > cap {
            let mut by_age: Vec<(String, DateTime<Utc>, u64)> = idx
                .entries
                .iter()
                .map(|(k, m)| (k.clone(), m.fetched_at_utc, m.size_bytes))
                .collect();
            by_age.sort_by_key(|(_, ts, _)| *ts);
            for (k, _, sz) in by_age {
                if total_bytes <= cap {
                    break;
                }
                if let Some(meta) = idx.entries.remove(&k) {
                    let _ = fs::remove_file(self.bucket_dir.join(&meta.filename));
                    total_bytes = total_bytes.saturating_sub(sz);
                    evicted_entries += 1;
                }
            }
        }

        let live_files: HashSet<&str> = idx.entries.values().map(|m| m.filename.as_str()).collect();
        let mut removed_orphans = 0usize;
        if let Ok(read_dir) = fs::read_dir(&self.bucket_dir) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name == "index.json" || name.ends_with(".tmp") || live_files.contains(name) {
                    continue;
                }
                if fs::remove_file(&path).is_ok() {
                    removed_orphans += 1;
                }
            }
        }

        if evicted_entries > 0 || !self.index_path.is_file() {
            let _ = self.save_index(&idx);
        }

        MediaEvictionReport {
            evicted_entries,
            removed_orphans,
            remaining_bytes: total_bytes,
        }
    }

    fn load_index(&self) -> MediaCacheIndex {
        fs::read_to_string(&self.index_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<MediaCacheIndex>(&raw).ok())
            .unwrap_or_default()
    }

    fn save_index(&self, idx: &MediaCacheIndex) -> SamResult<()> {
        fs::create_dir_all(&self.bucket_dir)?;
        let raw = serde_json::to_vec(idx)
            .map_err(|err| SamError::storage_io(format!("Failed serializing media cache index: {err}")))?;
        write_bytes_atomic(&self.index_path, &raw)
    }
}

fn detect_image_mime(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        Some(("image/png", "png"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some(("image/jpeg", "jpg"))
    } else {
        None
    }
}

fn sanitize_key(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "item".to_owned()
    } else {
        cleaned
    }
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> SamResult<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const MINI_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01";

    #[test]
    fn caches_images_and_evicts_unreferenced_and_orphan_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let store = MediaCacheStore::new(dir.path().join("avatars"));
        let uri1 = store.put_image("u_100", MINI_PNG)?;
        assert!(uri1.starts_with("data:image/png;base64,"));
        let _ = store.put_image("u_200", MINI_PNG)?;
        fs::write(dir.path().join("avatars").join("orphan.png"), MINI_PNG)?;

        let mut active = HashSet::new();
        active.insert("u_100".to_owned());
        let report = store.evict_stale_and_unreferenced(Some(&active), 3600, DEFAULT_MEDIA_CACHE_MAX_BYTES);
        assert_eq!(report.evicted_entries, 1);
        assert_eq!(report.removed_orphans, 1);
        assert!(store.get_fresh_data_uri("u_100", 3600).is_some());
        assert!(store.get_any_data_uri("u_200").is_none());
        Ok(())
    }
}
