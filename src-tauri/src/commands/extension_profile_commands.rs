//! Typed Tauri IPC commands for promoting profile-installed Chromium extensions and choosing custom browser binaries.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Use ConfigRegistry::set when persisting or clearing browser.external_chromium_path.
//! - 1.0.0 (2026-12-16): Split profile extension scanning/import and custom Chromium picker from extension_commands.rs.

use crate::browser::DetectedChromiumBrowser;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use crate::browser::ChromiumBrowserDiscovery;
use crate::commands::extension_commands::{ExtensionsStatusDto, build_extensions_status};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::config::ConfigValue;
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::extensions::{
    ExtensionDedupRegistry, ExtensionItemStatus, ExtensionSyncCoordinator,
    ProfileExtensionCandidate, ProfileExtensionImporter,
};
use std::collections::BTreeSet;
use tauri::State;

/// Scans `SAMData/profiles/chromium_*` for user-installed Chrome Web Store extensions not yet shared.
#[tauri::command]
pub async fn extensions_scan_profile_installed(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<ProfileExtensionCandidate>>, ()> {
    let reg = ExtensionDedupRegistry::load(&state.data_dir.join("Extensions").join("extension_registry.json"));
    let known_ids: BTreeSet<String> = reg.entries.values().filter_map(|e| e.store_id.clone()).collect();
    let list = ProfileExtensionImporter::scan_profiles(&state.data_dir.join("profiles"), &known_ids);
    Ok(SamCommandResponse::success(list))
}

/// Promotes profile-installed extensions into `SAMData/Extensions/` (Web Store `.crx` first, ZIP fallback if unlisted).
#[tauri::command]
pub async fn extensions_import_from_profile(
    state: State<'_, SamAppState>,
    extension_ids: Option<Vec<String>>,
) -> Result<SamCommandResponse<ExtensionsStatusDto>, ()> {
    let ext_src = state.data_dir.join("Extensions");
    let ext_unpacked = state.data_dir.join("ExtensionsUnpacked");
    let all = ProfileExtensionImporter::scan_profiles(&state.data_dir.join("profiles"), &BTreeSet::new());
    let selected: Vec<ProfileExtensionCandidate> = match extension_ids {
        Some(ids) if !ids.is_empty() => {
            let filter: BTreeSet<String> = ids.into_iter().map(|s| s.to_ascii_lowercase()).collect();
            all.into_iter().filter(|c| filter.contains(&c.extension_id)).collect()
        }
        _ => all,
    };
    if selected.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "No user-installed extensions were found inside isolated Chromium profiles",
        )));
    }

    for cand in &selected {
        let _ = ProfileExtensionImporter::promote_via_store_link(cand, &ext_src);
    }
    let first_sync = ExtensionSyncCoordinator::new()
        .sync_all(&ext_src, &ext_unpacked, &state.transport_factory)
        .await;
    let active_store_ids: BTreeSet<String> = first_sync
        .as_ref()
        .map(|s| {
            s.items
                .iter()
                .filter(|i| i.status == ExtensionItemStatus::Active)
                .filter_map(|i| i.store_id.clone())
                .collect()
        })
        .unwrap_or_default();

    for cand in &selected {
        if active_store_ids.contains(&cand.extension_id) {
            state.record_audit(AuditLevel::Info, "extensions", &format!("Promoted profile extension '{}' v{} ({}) via Chrome Web Store", cand.name, cand.version, cand.extension_id)).await;
        } else if ProfileExtensionImporter::promote_via_zip_package(cand, &ext_src).is_ok() {
            state.record_audit(AuditLevel::Warn, "extensions", &format!("Store download unavailable for '{}' v{}; packaged local profile copy as ZIP", cand.name, cand.version)).await;
        }
    }

    Ok(SamCommandResponse::from_result(build_extensions_status(&state).await))
}

/// Opens a native desktop file dialog to select a custom Chromium browser executable and saves it to `config.toml`.
#[tauri::command]
pub async fn extensions_pick_custom_browser(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Option<DetectedChromiumBrowser>>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        #[allow(unused_mut)]
        let mut dlg = rfd::AsyncFileDialog::new().set_title("Select External Chromium Browser Executable");
        #[cfg(target_os = "windows")]
        {
            dlg = dlg.add_filter("Browser Executable (*.exe)", &["exe"]);
        }
        let Some(handle) = dlg.pick_file().await else {
            return Ok(SamCommandResponse::success(None));
        };
        let path = handle.path().to_path_buf();
        let path_str = path.display().to_string();
        let detected = ChromiumBrowserDiscovery::inspect_path(&path, true);
        {
            let mut cfg = state.config.write().await;
            if let Err(err) = cfg.set("browser.external_chromium_path", ConfigValue::String(path_str.clone())) {
                return Ok(SamCommandResponse::failure(err));
            }
            if let Err(err) = cfg.save_toml_atomic(&state.data_dir.join("config.toml")) {
                return Ok(SamCommandResponse::failure(err));
            }
        }
        state.record_audit(AuditLevel::Info, "browser", &format!("Saved custom Chromium binary: {} ({path_str})", detected.display_name)).await;
        Ok(SamCommandResponse::success(Some(detected)))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = state;
        Ok(SamCommandResponse::failure(SamError::platform_unsupported(
            "Custom external Chromium selection is only supported on desktop platforms",
        )))
    }
}

/// Clears any custom browser override so SAM auto-selects the highest-compatibility Chromium browser.
#[tauri::command]
pub async fn extensions_clear_custom_browser(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<ExtensionsStatusDto>, ()> {
    {
        let mut cfg = state.config.write().await;
        if let Err(err) = cfg.set("browser.external_chromium_path", ConfigValue::String(String::new())) {
            return Ok(SamCommandResponse::failure(err));
        }
        if let Err(err) = cfg.save_toml_atomic(&state.data_dir.join("config.toml")) {
            return Ok(SamCommandResponse::failure(err));
        }
    }
    state.record_audit(AuditLevel::Info, "browser", "Cleared custom external Chromium path; reverted to automatic ranking").await;
    Ok(SamCommandResponse::from_result(build_extensions_status(&state).await))
}
