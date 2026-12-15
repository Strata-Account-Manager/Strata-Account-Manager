//! Silent 1-hour TTL disk cache for Top 20 most-playing public experiences.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial TopChartsCache storing ephemeral Top 20 metadata atomically with TTL freshness checks.

use crate::error::{SamError, SamResult};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::PathBuf;

/// Default silent refresh cadence for Top 20 playing experiences (1 hour).
pub const DEFAULT_TOP_CHARTS_TTL_SECS: i64 = 3_600;

/// Single cached entry inside the Top 20 playing experiences list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedTopExperience {
    /// Display rank (`1..=20`).
    pub rank: u32,
    /// Numeric Roblox Universe ID.
    pub universe_id: u64,
    /// Numeric Root Place ID used for direct Deep Link joining.
    pub root_place_id: u64,
    /// Public experience title fetched client-side from Roblox Charts.
    pub name: String,
    /// Concurrent active player count reported by Roblox Charts.
    pub player_count: u64,
    /// Optional public genre label.
    #[serde(default)]
    pub genre: String,
}

/// Disk snapshot of the Top 20 chart list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopChartsSnapshot {
    /// UTC timestamp when this snapshot was fetched.
    pub fetched_at_utc: DateTime<Utc>,
    /// Ordered list of up to 20 experiences.
    pub items: Vec<CachedTopExperience>,
}

/// Manages `SAMData/cache/top20_charts.json` with atomic writes and TTL validation.
pub struct TopChartsCache {
    snapshot_path: PathBuf,
}

impl TopChartsCache {
    /// Creates a cache pointing at `cache_root/top20_charts.json`.
    pub fn new(cache_root: impl Into<PathBuf>) -> Self {
        Self {
            snapshot_path: cache_root.into().join("top20_charts.json"),
        }
    }

    /// Loads the latest cached snapshot from disk, if present and valid.
    pub fn load(&self) -> Option<TopChartsSnapshot> {
        fs::read_to_string(&self.snapshot_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<TopChartsSnapshot>(&raw).ok())
            .filter(|snap| !snap.items.is_empty())
    }

    /// Returns true if `snapshot` is missing or older than `ttl_secs`.
    pub fn is_stale(snapshot: Option<&TopChartsSnapshot>, ttl_secs: i64) -> bool {
        let Some(snap) = snapshot else {
            return true;
        };
        let age_secs = (Utc::now() - snap.fetched_at_utc).num_seconds();
        age_secs < 0 || age_secs >= ttl_secs.max(300)
    }

    /// Persists a freshly fetched Top 20 list atomically to disk.
    pub fn save(&self, items: Vec<CachedTopExperience>) -> SamResult<TopChartsSnapshot> {
        if let Some(parent) = self.snapshot_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let snapshot = TopChartsSnapshot {
            fetched_at_utc: Utc::now(),
            items,
        };
        let bytes = serde_json::to_vec(&snapshot).map_err(|err| {
            SamError::storage_io(format!("Failed serializing top20_charts.json: {err}"))
        })?;
        let tmp = self.snapshot_path.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        if self.snapshot_path.exists() {
            let _ = fs::remove_file(&self.snapshot_path);
        }
        fs::rename(&tmp, &self.snapshot_path)?;
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use tempfile::tempdir;

    #[test]
    fn saves_loads_and_evaluates_one_hour_ttl() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let cache = TopChartsCache::new(dir.path());
        assert!(TopChartsCache::is_stale(cache.load().as_ref(), DEFAULT_TOP_CHARTS_TTL_SECS));

        let saved = cache.save(vec![CachedTopExperience {
            rank: 1,
            universe_id: 994732206,
            root_place_id: 2753915549,
            name: "Sample Experience".to_owned(),
            player_count: 150_000,
            genre: "Adventure".to_owned(),
        }])?;
        assert!(!TopChartsCache::is_stale(Some(&saved), DEFAULT_TOP_CHARTS_TTL_SECS));

        let mut aged = saved;
        aged.fetched_at_utc = Utc::now() - Duration::seconds(3_605);
        assert!(TopChartsCache::is_stale(Some(&aged), DEFAULT_TOP_CHARTS_TTL_SECS));
        Ok(())
    }
}
