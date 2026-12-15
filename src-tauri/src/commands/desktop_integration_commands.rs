//! Desktop integration Tauri commands for Start with Windows, external browser discovery, and Explorer state persistence.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-16): Wire system_discover_external_browsers to ChromiumBrowserDiscovery ranked list respecting custom browser path.
//! - 1.0.2 (2026-12-14): Support Start-at-Login autostart natively on Windows (HKCU Run), macOS (LaunchAgent), and Linux (XDG .desktop).
//! - 1.0.1 (2026-12-14): Add atomic SAMData/explorer_state.json load/save commands for auto-persisting Servers & Universe Explorer inputs.
//! - 1.0.0 (2026-12-13): Split desktop integration commands (HKCU autostart and external Chromium discovery) into a dedicated module.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use serde::{Deserialize, Serialize};
use std::io::Write;
use tauri::State;

/// Persisted UI inputs for the Servers, Player Finder & Outfit Explorer tab (`SAMData/explorer_state.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExplorerStateDto {
    /// Last active sub-tab (`public`, `vip`, `finder`, `universe`, `outfits`).
    #[serde(default)]
    pub sub_tab: String,
    /// Last entered Roblox Place ID.
    #[serde(default)]
    pub place_id: String,
    /// Last entered Player Finder username or numeric User ID.
    #[serde(default)]
    pub target_user_query: String,
    /// Last entered VIP / Private Server share URL.
    #[serde(default)]
    pub vip_link: String,
    /// Last entered Roblox Universe ID.
    #[serde(default)]
    pub universe_id: String,
    /// Last entered Outfit / Avatar Inspector username or numeric User ID.
    #[serde(default)]
    pub outfit_query: String,
}

/// Returns whether Start-at-Login is currently enabled on the host OS.
#[tauri::command]
pub async fn system_get_autostart() -> Result<SamCommandResponse<bool>, ()> {
    #[cfg(target_os = "windows")]
    {
        Ok(SamCommandResponse::from_result(
            sam_platform_windows::WindowsAutoStartManager::is_enabled(),
        ))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(SamCommandResponse::from_result(
            sam_platform_macos::MacOsAutoStartManager::is_enabled(),
        ))
    }
    #[cfg(target_os = "linux")]
    {
        Ok(SamCommandResponse::from_result(
            sam_platform_linux::LinuxAutoStartManager::is_enabled(),
        ))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Ok(SamCommandResponse::success(false))
    }
}

/// Enables or disables Start-at-Login (with optional `--minimized` argument) on Windows, macOS, and Linux.
#[tauri::command]
pub async fn system_set_autostart(
    state: State<'_, SamAppState>,
    enabled: bool,
    start_minimized: Option<bool>,
) -> Result<SamCommandResponse<bool>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(err) => {
                return Ok(SamCommandResponse::failure(SamError::storage_io(format!(
                    "Failed resolving executable path: {err}"
                ))));
            }
        };
        let min_flag = start_minimized.unwrap_or(false);
        #[cfg(target_os = "windows")]
        let res = sam_platform_windows::WindowsAutoStartManager::set_enabled(enabled, &exe, min_flag);
        #[cfg(target_os = "macos")]
        let res = sam_platform_macos::MacOsAutoStartManager::set_enabled(enabled, &exe, min_flag);
        #[cfg(target_os = "linux")]
        let res = sam_platform_linux::LinuxAutoStartManager::set_enabled(enabled, &exe, min_flag);

        if res.is_ok() {
            state
                .record_audit(
                    AuditLevel::Info,
                    "system",
                    &format!("OS Start-at-Login set to {enabled}"),
                )
                .await;
        }
        Ok(SamCommandResponse::from_result(res))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (state, enabled, start_minimized);
        Ok(SamCommandResponse::failure(SamError::platform_unsupported(
            "Start-at-Login is only supported on desktop platforms",
        )))
    }
}

/// Lists detected external Chromium browsers ranked by extension compatibility.
#[tauri::command]
pub async fn system_discover_external_browsers(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<String>>, ()> {
    let custom = {
        let cfg = state.config.read().await;
        cfg.get_str("browser.external_chromium_path").unwrap_or("").to_owned()
    };
    let custom_opt = if custom.trim().is_empty() { None } else { Some(custom.as_str()) };
    let list = crate::browser::ExternalChromiumLauncher::discover_browsers(custom_opt)
        .into_iter()
        .map(|b| b.path)
        .collect();
    Ok(SamCommandResponse::success(list))
}

/// Loads persisted Servers & Universe Explorer inputs from portable `SAMData/explorer_state.json`.
#[tauri::command]
pub async fn system_load_explorer_state(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<ExplorerStateDto>, ()> {
    let path = state.data_dir.join("explorer_state.json");
    if !path.is_file() {
        return Ok(SamCommandResponse::success(ExplorerStateDto::default()));
    }
    let parsed = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<ExplorerStateDto>(&raw).ok())
        .unwrap_or_default();
    Ok(SamCommandResponse::success(parsed))
}

/// Atomically persists Servers & Universe Explorer inputs into portable `SAMData/explorer_state.json`.
#[tauri::command]
pub async fn system_save_explorer_state(
    state: State<'_, SamAppState>,
    payload: ExplorerStateDto,
) -> Result<SamCommandResponse<bool>, ()> {
    let path = state.data_dir.join("explorer_state.json");
    let tmp = state.data_dir.join("explorer_state.json.tmp");
    let encoded = match serde_json::to_string_pretty(&payload) {
        Ok(s) => s,
        Err(err) => {
            return Ok(SamCommandResponse::failure(SamError::storage_io(format!(
                "Failed serializing explorer state: {err}"
            ))));
        }
    };
    let write_res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(encoded.as_bytes())?;
        f.sync_all()?;
        drop(f);
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        std::fs::rename(&tmp, &path)?;
        Ok(())
    })();
    match write_res {
        Ok(()) => Ok(SamCommandResponse::success(true)),
        Err(err) => Ok(SamCommandResponse::failure(SamError::storage_io(format!(
            "Failed saving explorer_state.json: {err}"
        )))),
    }
}
