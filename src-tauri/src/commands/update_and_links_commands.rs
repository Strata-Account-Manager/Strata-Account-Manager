//! Typed Tauri IPC commands for one-time GitHub Release update notices and safe external URL opening.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Add detect_host_os_device_name helper delegating to the compile-time 5-OS platform adapters.
//! - 1.0.0 (2026-12-15): Initial update_and_links_commands exposing system_check_update_notice and 5-OS system_open_external_url.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::updates::{DEFAULT_GITHUB_LATEST_RELEASE_API, GitHubReleaseChecker, UpdateNoticeDto};
use tauri::State;

/// Detects the native default device name using the compile-time host OS platform adapter.
pub fn detect_host_os_device_name() -> String {
    #[cfg(target_os = "windows")]
    {
        sam_platform_windows::detect_windows_device_name()
    }
    #[cfg(target_os = "macos")]
    {
        sam_platform_macos::detect_macos_device_name()
    }
    #[cfg(target_os = "linux")]
    {
        sam_platform_linux::detect_linux_device_name()
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        sam_platform_mobile::detect_mobile_device_name()
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "linux",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        "SAM-Device".to_owned()
    }
}

/// Silently checks GitHub Releases for a newer stable SAM release using `ETag` conditional caching.
/// Returns `Ok(None)` when update checks are disabled or GitHub responds `304 Not Modified`.
#[tauri::command]
pub async fn system_check_update_notice(
    state: State<'_, SamAppState>,
    previous_etag: Option<String>,
    force: Option<bool>,
) -> Result<SamCommandResponse<Option<UpdateNoticeDto>>, ()> {
    let (enabled, api_url) = {
        let cfg = state.config.read().await;
        (
            cfg.get_bool("updates.check_enabled").unwrap_or(true),
            cfg.get_str("updates.github_releases_api_url")
                .unwrap_or(DEFAULT_GITHUB_LATEST_RELEASE_API)
                .to_owned(),
        )
    };
    if !enabled && !force.unwrap_or(false) {
        return Ok(SamCommandResponse::success(None));
    }

    let checker = match GitHubReleaseChecker::new(api_url, 8_000) {
        Ok(c) => c,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let current = env!("CARGO_PKG_VERSION");
    let res = checker.check(current, previous_etag.as_deref()).await;
    Ok(SamCommandResponse::from_result(res))
}

/// Opens a strictly validated external URL (`https://`, `roblox://`, `roblox-player:`, `intent://`)
/// using the native OS URL handler. Returns `false` on mobile so the frontend shell delegates to
/// native WebView / mobile link navigation.
#[tauri::command]
pub async fn system_open_external_url(url: String) -> Result<SamCommandResponse<bool>, ()> {
    let trimmed = url.trim();
    let allowed = trimmed.starts_with("https://")
        || trimmed.starts_with("roblox://")
        || trimmed.starts_with("roblox-player:")
        || trimmed.starts_with("intent://");
    if !allowed {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Only https://, roblox://, roblox-player:, and intent:// URLs may be opened externally",
        )));
    }

    #[cfg(target_os = "windows")]
    {
        return match sam_platform_windows::open_windows_protocol_uri(trimmed) {
            Ok(()) => Ok(SamCommandResponse::success(true)),
            Err(err) => Ok(SamCommandResponse::failure(err)),
        };
    }
    #[cfg(target_os = "macos")]
    {
        return match sam_platform_macos::open_macos_url(trimmed) {
            Ok(()) => Ok(SamCommandResponse::success(true)),
            Err(err) => Ok(SamCommandResponse::failure(err)),
        };
    }
    #[cfg(target_os = "linux")]
    {
        return match sam_platform_linux::open_linux_url(trimmed) {
            Ok(()) => Ok(SamCommandResponse::success(true)),
            Err(err) => Ok(SamCommandResponse::failure(err)),
        };
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = trimmed;
        Ok(SamCommandResponse::success(false))
    }
}
