//! Typed Tauri IPC commands for `SAMData/Extensions/` synchronization, link lists, and folder opening.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Expose storage_sync_enabled and add extensions_set_enabled, extensions_remove, and extensions_open_item_folder IPC commands.
//! - 1.0.1 (2026-12-16): Split profile extension import and custom Chromium picker into extension_profile_commands.rs.
//! - 1.0.0 (2026-12-16): Initial extension_commands wiring ExtensionSyncCoordinator, link pasting, and folder opener.

use crate::browser::{ChromiumBrowserDiscovery, DetectedChromiumBrowser};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::extensions::{
    ExtensionLinkReader, ExtensionLogEntry, ExtensionMutator, ExtensionReadmeBootstrap,
    ExtensionSyncCoordinator, ExtensionSyncSummary, ProfileExtensionCandidate,
    ProfileExtensionImporter, normalize_launch_path,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use tauri::State;

/// Full status payload rendered inside the Extensions Manager UI panel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionsStatusDto {
    /// Absolute normalized path to `SAMData/Extensions/`.
    pub extensions_dir: String,
    /// Installed Chromium-family browsers ranked by `--load-extension` compatibility.
    pub browsers: Vec<DetectedChromiumBrowser>,
    /// Persisted custom Chromium executable path (`""` when auto-selecting).
    pub custom_browser_path: String,
    /// Whether newly installed profile extensions auto-promote after browser exit.
    pub auto_import_profile_extensions: bool,
    /// Whether two-way extension storage sync (Local, Sync, IndexedDB) is enabled.
    pub storage_sync_enabled: bool,
    /// Latest synchronization summary including per-extension manifest details & errors.
    pub summary: ExtensionSyncSummary,
    /// Unimported Chrome Web Store extensions detected inside `SAMData/profiles/chromium_*`.
    pub profile_candidates: Vec<ProfileExtensionCandidate>,
}

/// Mirrors structured extension subsystem logs into SAM's redacted Live Console audit stream.
pub(crate) async fn forward_extension_logs(state: &SamAppState, logs: &[ExtensionLogEntry]) {
    for entry in logs {
        let level = match entry.level.as_str() {
            "error" => AuditLevel::Error,
            "warn" => AuditLevel::Warn,
            _ => AuditLevel::Info,
        };
        state.record_audit(level, "extensions", &entry.message).await;
    }
}

pub(crate) async fn build_extensions_status(state: &SamAppState) -> Result<ExtensionsStatusDto, SamError> {
    let ext_src = state.data_dir.join("Extensions");
    let ext_unpacked = state.data_dir.join("ExtensionsUnpacked");
    let summary = ExtensionSyncCoordinator::new()
        .sync_all(&ext_src, &ext_unpacked, &state.transport_factory)
        .await?;
    forward_extension_logs(state, &summary.logs).await;

    let (custom_browser_path, auto_import, storage_sync_enabled) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("browser.external_chromium_path").unwrap_or("").to_owned(),
            cfg.get_bool("browser.auto_import_profile_extensions").unwrap_or(false),
            cfg.get_bool("browser.extension_storage_sync_enabled").unwrap_or(true),
        )
    };
    let custom_opt = (!custom_browser_path.trim().is_empty()).then_some(custom_browser_path.as_str());
    let browsers = ChromiumBrowserDiscovery::discover_all(custom_opt);
    let known_ids: BTreeSet<String> = summary.items.iter().filter_map(|i| i.store_id.clone()).collect();
    let profile_candidates = ProfileExtensionImporter::scan_profiles(&state.data_dir.join("profiles"), &known_ids);

    Ok(ExtensionsStatusDto {
        extensions_dir: normalize_launch_path(&ext_src),
        browsers,
        custom_browser_path,
        auto_import_profile_extensions: auto_import,
        storage_sync_enabled,
        summary,
        profile_candidates,
    })
}

/// Synchronizes `SAMData/Extensions/` (archives, link lists, unpacked folders) into `SAMData/ExtensionsUnpacked/`.
#[tauri::command]
pub async fn auth_sync_extensions_folder(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<ExtensionSyncSummary>, ()> {
    let ext_src = state.data_dir.join("Extensions");
    let ext_unpacked = state.data_dir.join("ExtensionsUnpacked");
    match ExtensionSyncCoordinator::new()
        .sync_all(&ext_src, &ext_unpacked, &state.transport_factory)
        .await
    {
        Ok(summary) => {
            forward_extension_logs(&state, &summary.logs).await;
            Ok(SamCommandResponse::success(summary))
        }
        Err(err) => {
            state.record_audit(AuditLevel::Error, "extensions", &format!("Extension sync failed: {}", err.message())).await;
            Ok(SamCommandResponse::failure(err))
        }
    }
}

/// Returns complete extensions status, detected Chromium browsers, and profile-installed extension candidates.
#[tauri::command]
pub async fn extensions_get_status(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<ExtensionsStatusDto>, ()> {
    Ok(SamCommandResponse::from_result(build_extensions_status(&state).await))
}

/// Parses 1+ Chrome Web Store or direct `.crx` links pasted in the UI, saves them to `extension_links.txt`, and syncs.
#[tauri::command]
pub async fn extensions_add_links(
    state: State<'_, SamAppState>,
    raw_text: String,
) -> Result<SamCommandResponse<ExtensionsStatusDto>, ()> {
    let extracted = ExtensionLinkReader::extract_links_from_text(&raw_text);
    if extracted.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "No valid Chrome Web Store or direct .crx URLs were detected in your input",
        )));
    }
    let urls: Vec<String> = extracted.into_iter().map(|e| e.url).collect();
    match ExtensionReadmeBootstrap::append_links(&state.data_dir.join("Extensions"), &urls) {
        Ok(added) => {
            state.record_audit(AuditLevel::Info, "extensions", &format!("Added {added} extension link(s) to SAMData/Extensions/extension_links.txt")).await;
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    }
    Ok(SamCommandResponse::from_result(build_extensions_status(&state).await))
}

/// Ensures `SAMData/Extensions/README.txt` exists and opens the folder in the host OS file manager.
#[tauri::command]
pub async fn extensions_open_folder(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<String>, ()> {
    let dir = state.data_dir.join("Extensions");
    if let Err(err) = ExtensionReadmeBootstrap::ensure_dir_with_readme(&dir) {
        return Ok(SamCommandResponse::failure(err));
    }
    #[cfg(target_os = "windows")]
    let spawn_res = std::process::Command::new("explorer.exe").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let spawn_res = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(target_os = "linux")]
    let spawn_res = std::process::Command::new("xdg-open").arg(&dir).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        return Ok(SamCommandResponse::success(normalize_launch_path(&dir)));
    }
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    match spawn_res {
        Ok(_) => Ok(SamCommandResponse::success(normalize_launch_path(&dir))),
        Err(err) => Ok(SamCommandResponse::failure(SamError::storage_io(format!(
            "Failed opening Extensions folder: {err}"
        )))),
    }
}

/// Enables or disables a single tracked extension without deleting its source package.
#[tauri::command]
pub async fn extensions_set_enabled(
    state: State<'_, SamAppState>,
    key: String,
    enabled: bool,
) -> Result<SamCommandResponse<ExtensionsStatusDto>, ()> {
    let ext_src = state.data_dir.join("Extensions");
    if let Err(err) = ExtensionMutator::set_enabled(&ext_src, &key, enabled) {
        return Ok(SamCommandResponse::failure(err));
    }
    state
        .record_audit(
            AuditLevel::Info,
            "extensions",
            &format!("{} extension '{}'", if enabled { "Enabled" } else { "Disabled" }, key),
        )
        .await;
    Ok(SamCommandResponse::from_result(build_extensions_status(&state).await))
}

/// Permanently removes an extension 1-to-1 (source file/folder/link, downloaded cache, and unpacked dir).
#[tauri::command]
pub async fn extensions_remove(
    state: State<'_, SamAppState>,
    key: String,
) -> Result<SamCommandResponse<ExtensionsStatusDto>, ()> {
    let ext_src = state.data_dir.join("Extensions");
    let ext_unpacked = state.data_dir.join("ExtensionsUnpacked");
    match ExtensionMutator::remove_extension(&ext_src, &ext_unpacked, &key) {
        Ok(_) => {
            state
                .record_audit(AuditLevel::Info, "extensions", &format!("Removed extension '{key}' and cleaned unpacked directory"))
                .await;
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    }
    Ok(SamCommandResponse::from_result(build_extensions_status(&state).await))
}

/// Opens an individual unpacked extension folder contained inside `SAMData/` in the host desktop file manager.
#[tauri::command]
pub async fn extensions_open_item_folder(
    state: State<'_, SamAppState>,
    path: String,
) -> Result<SamCommandResponse<String>, ()> {
    let target = PathBuf::from(path.trim());
    let (Ok(canon_root), Ok(canon_target)) = (std::fs::canonicalize(&state.data_dir), std::fs::canonicalize(&target)) else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input("Extension directory does not exist")));
    };
    if !canon_target.starts_with(&canon_root) || !canon_target.is_dir() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Blocked opening folder outside SAMData extensions directory",
        )));
    }
    #[cfg(target_os = "windows")]
    let spawn_res = std::process::Command::new("explorer.exe").arg(&canon_target).spawn();
    #[cfg(target_os = "macos")]
    let spawn_res = std::process::Command::new("open").arg(&canon_target).spawn();
    #[cfg(target_os = "linux")]
    let spawn_res = std::process::Command::new("xdg-open").arg(&canon_target).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        return Ok(SamCommandResponse::success(normalize_launch_path(&canon_target)));
    }
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    match spawn_res {
        Ok(_) => Ok(SamCommandResponse::success(normalize_launch_path(&canon_target))),
        Err(err) => Ok(SamCommandResponse::failure(SamError::storage_io(format!(
            "Failed opening extension folder: {err}"
        )))),
    }
}
