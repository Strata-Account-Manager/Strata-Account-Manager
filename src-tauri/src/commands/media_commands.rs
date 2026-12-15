//! Silent client-side media cache commands for account avatar headshots and Top 20 playing experiences.
//!
//! Fetches public `150x150` thumbnails on demand via [`RobloxHttpPipeline`], persists them in an
//! ephemeral local disk cache (`SAMData/cache/`), and evicts stale or removed entries automatically
//! without emitting noisy console errors or user toasts.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial media_commands exposing silent avatar caching/pruning and 1-hour Top 20 playing cache.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::roblox_api::games::{ThumbnailClient, TopChartsClient};
use sam_core::storage::{
    DEFAULT_MEDIA_CACHE_MAX_BYTES, DEFAULT_TOP_CHARTS_TTL_SECS, MediaCacheStore, TopChartsCache,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use tauri::State;

/// Ranked Top 20 playing experience returned to Quick Join with optional cached icon data URI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopPlayingExperienceDto {
    /// Display rank (`1..=20`).
    pub rank: u32,
    /// Numeric Roblox Universe ID.
    pub universe_id: u64,
    /// Numeric Root Place ID used for direct 5-OS Deep Link launching.
    pub root_place_id: u64,
    /// Public experience title fetched client-side from Roblox Charts.
    pub name: String,
    /// Concurrent active player count.
    pub player_count: u64,
    /// Optional public genre label.
    pub genre: String,
    /// Ephemeral cached `150x150` `data:image/...;base64,...` icon URI when available.
    pub icon_data_uri: Option<String>,
}

/// Top 20 playing experiences response payload for Quick Join.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopPlayingResponseDto {
    /// UTC RFC-3339 timestamp of when the snapshot was last refreshed.
    pub fetched_at_utc: Option<String>,
    /// True when served from disk cache (fresh or silent offline fallback).
    pub from_cache: bool,
    /// Ordered list of up to 20 playing experiences.
    pub items: Vec<TopPlayingExperienceDto>,
}

/// Silently resolves and caches `150x150` avatar headshots (`user_id -> data URI`) for visible accounts.
#[tauri::command]
pub async fn media_get_account_avatars(
    state: State<'_, SamAppState>,
    user_ids: Vec<u64>,
    force_refresh: Option<bool>,
) -> Result<SamCommandResponse<BTreeMap<u64, String>>, ()> {
    let force = force_refresh.unwrap_or(false);
    let (thumbs_url, avatar_ttl, max_bytes) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("roblox.thumbnails_base_url")
                .unwrap_or("https://thumbnails.roblox.com")
                .to_owned(),
            cfg.get_i64("cache.avatar_ttl_secs").unwrap_or(86_400),
            cfg.get_i64("cache.media_max_bytes")
                .ok()
                .and_then(|v| u64::try_from(v).ok())
                .unwrap_or(DEFAULT_MEDIA_CACHE_MAX_BYTES),
        )
    };

    let store = MediaCacheStore::new(state.data_dir.join("cache").join("avatars"));
    let mut out = BTreeMap::new();
    let mut missing = Vec::new();
    let mut seen = HashSet::new();

    for uid in user_ids {
        if uid == 0 || !seen.insert(uid) {
            continue;
        }
        let key = format!("u_{uid}");
        if !force
            && let Some(fresh) = store.get_fresh_data_uri(&key, avatar_ttl)
        {
            out.insert(uid, fresh);
            continue;
        }
        if let Some(stale) = store.get_any_data_uri(&key) {
            out.insert(uid, stale);
        }
        missing.push(uid);
    }

    if !missing.is_empty() {
        let client = ThumbnailClient::new(thumbs_url);
        if let Ok(urls) = client
            .fetch_avatar_headshot_urls(&state.pipeline, &missing, None)
            .await
        {
            for (uid, url) in urls {
                if let Ok(bytes) = client.download_image_bytes(&state.pipeline, &url, None).await
                    && let Ok(uri) = store.put_image(&format!("u_{uid}"), &bytes)
                {
                    out.insert(uid, uri);
                }
            }
            let _ = store.evict_stale_and_unreferenced(None, avatar_ttl.saturating_mul(2), max_bytes);
        }
    }

    Ok(SamCommandResponse::success(out))
}

/// Silently evicts cached avatar headshots whose `user_id` is no longer present in the vault.
#[tauri::command]
pub async fn media_prune_unused_avatars(
    state: State<'_, SamAppState>,
    active_user_ids: Vec<u64>,
) -> Result<SamCommandResponse<usize>, ()> {
    let (avatar_ttl, max_bytes) = {
        let cfg = state.config.read().await;
        (
            cfg.get_i64("cache.avatar_ttl_secs").unwrap_or(86_400),
            cfg.get_i64("cache.media_max_bytes")
                .ok()
                .and_then(|v| u64::try_from(v).ok())
                .unwrap_or(DEFAULT_MEDIA_CACHE_MAX_BYTES),
        )
    };
    let active_keys: HashSet<String> = active_user_ids
        .into_iter()
        .filter(|id| *id > 0)
        .map(|id| format!("u_{id}"))
        .collect();
    let store = MediaCacheStore::new(state.data_dir.join("cache").join("avatars"));
    let report = store.evict_stale_and_unreferenced(Some(&active_keys), avatar_ttl, max_bytes);
    Ok(SamCommandResponse::success(
        report.evicted_entries + report.removed_orphans,
    ))
}

/// Returns Top 20 currently most-playing public experiences with silent 1-hour TTL caching & GC eviction.
#[tauri::command]
pub async fn servers_get_top_playing_experiences(
    state: State<'_, SamAppState>,
    force_refresh: Option<bool>,
) -> Result<SamCommandResponse<TopPlayingResponseDto>, ()> {
    let force = force_refresh.unwrap_or(false);
    let (apis_url, thumbs_url, charts_ttl, max_bytes) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("roblox.apis_base_url")
                .unwrap_or("https://apis.roblox.com")
                .to_owned(),
            cfg.get_str("roblox.thumbnails_base_url")
                .unwrap_or("https://thumbnails.roblox.com")
                .to_owned(),
            cfg.get_i64("cache.top_charts_ttl_secs")
                .unwrap_or(DEFAULT_TOP_CHARTS_TTL_SECS),
            cfg.get_i64("cache.media_max_bytes")
                .ok()
                .and_then(|v| u64::try_from(v).ok())
                .unwrap_or(DEFAULT_MEDIA_CACHE_MAX_BYTES),
        )
    };

    let cache_root = state.data_dir.join("cache");
    let charts_cache = TopChartsCache::new(&cache_root);
    let icon_store = MediaCacheStore::new(cache_root.join("experiences"));
    let existing = charts_cache.load();
    let needs_refresh = force || TopChartsCache::is_stale(existing.as_ref(), charts_ttl);

    let mut from_cache = true;
    let snapshot = if needs_refresh {
        let charts_client = TopChartsClient::new(apis_url);
        match charts_client.fetch_top_playing(&state.pipeline, None).await {
            Ok(fresh_items) => {
                from_cache = false;
                let saved = charts_cache.save(fresh_items).ok();
                if let Some(ref snap) = saved {
                    let missing_universes: Vec<u64> = snap
                        .items
                        .iter()
                        .map(|i| i.universe_id)
                        .filter(|uid| {
                            force
                                || icon_store
                                    .get_fresh_data_uri(&format!("g_{uid}"), charts_ttl.saturating_mul(2))
                                    .is_none()
                        })
                        .collect();
                    if !missing_universes.is_empty() {
                        let thumb_client = ThumbnailClient::new(thumbs_url);
                        if let Ok(urls) = thumb_client
                            .fetch_universe_icon_urls(&state.pipeline, &missing_universes, None)
                            .await
                        {
                            for (uid, url) in urls {
                                if let Ok(bytes) =
                                    thumb_client.download_image_bytes(&state.pipeline, &url, None).await
                                {
                                    let _ = icon_store.put_image(&format!("g_{uid}"), &bytes);
                                }
                            }
                        }
                    }
                    let active_keys: HashSet<String> = snap
                        .items
                        .iter()
                        .map(|i| format!("g_{}", i.universe_id))
                        .collect();
                    let _ = icon_store.evict_stale_and_unreferenced(
                        Some(&active_keys),
                        charts_ttl.saturating_mul(4),
                        max_bytes,
                    );
                }
                saved.or(existing)
            }
            Err(_) => existing,
        }
    } else {
        existing
    };

    let (fetched_at_utc, items) = match snapshot {
        Some(snap) => {
            let mapped = snap
                .items
                .into_iter()
                .map(|item| {
                    let icon_data_uri = icon_store.get_any_data_uri(&format!("g_{}", item.universe_id));
                    TopPlayingExperienceDto {
                        rank: item.rank,
                        universe_id: item.universe_id,
                        root_place_id: item.root_place_id,
                        name: item.name,
                        player_count: item.player_count,
                        genre: item.genre,
                        icon_data_uri,
                    }
                })
                .collect();
            (Some(snap.fetched_at_utc.to_rfc3339()), mapped)
        }
        None => (None, Vec::new()),
    };

    Ok(SamCommandResponse::success(TopPlayingResponseDto {
        fetched_at_utc,
        from_cache,
        items,
    }))
}
