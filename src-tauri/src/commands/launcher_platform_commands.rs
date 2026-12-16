//! Typed Tauri IPC commands for active OS protocol handler diagnostics, macOS APFS slot cleanup,
//! and Linux Sober isolated `$HOME` profile management.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial launcher_platform_commands extracted from launcher_batch_commands for single-responsibility platform diagnostics and slot maintenance.

use crate::state::{SamAppState, SamCommandResponse};
#[cfg(target_os = "macos")]
use sam_core::diagnostics::AuditLevel;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::launcher::PlatformClientRuntime;
use serde::{Deserialize, Serialize};
use tauri::State;

/// Active OS protocol handler and launch mode diagnostics shown in Settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolHandlerDto {
    /// Host OS slug (`windows`, `macos`, `linux`, `android`, `ios`).
    pub os_platform: String,
    /// Classifier slug (`bloxstrap`, `fishstrap`, `official_roblox`, `sober_flatpak`, `macos_roblox_app`, `native_mobile`).
    pub kind: String,
    /// Human-readable handler display name.
    pub display_name: String,
    /// Detected executable or bundle path when applicable.
    pub executable_path: Option<String>,
    /// Current runtime launch mode slug (`protocol`, `direct_exe`, `macos_apfs_multi`, `linux_sober_isolated`, etc.).
    pub launch_mode: String,
    /// Number of cached APFS slots on macOS or Sober profiles on Linux.
    pub cloned_slots: usize,
}

/// Summary entry describing one isolated Linux Sober `$HOME` profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinuxSoberProfileDto {
    /// Validated profile directory identifier (e.g. `acc_a1b2c3d4`).
    pub profile_id: String,
    /// Absolute directory path on disk.
    pub path: String,
    /// Approximate private disk usage in kilobytes.
    pub size_kb: u64,
    /// True when read-only host APK assets are shared to avoid 200 MB duplication.
    pub has_shared_assets: bool,
}

/// Returns active OS protocol handler diagnostics across all 5 operating systems.
#[tauri::command]
pub async fn launcher_get_protocol_handler(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<ProtocolHandlerDto>, ()> {
    #[cfg(target_os = "windows")]
    {
        let info = state.platform_runtime.protocol_handler_info();
        let kind = serde_json::to_value(info.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unregistered".to_owned());
        return Ok(SamCommandResponse::success(ProtocolHandlerDto {
            os_platform: "windows".to_owned(),
            kind,
            display_name: info.display_name,
            executable_path: info.executable_path.map(|p| p.display().to_string()),
            launch_mode: state.platform_runtime.preferred_launcher_mode().to_owned(),
            cloned_slots: 0,
        }));
    }
    #[cfg(target_os = "macos")]
    {
        let path = state.platform_runtime.app_bundle_path().display().to_string();
        let exists = state.platform_runtime.app_bundle_path().exists();
        return Ok(SamCommandResponse::success(ProtocolHandlerDto {
            os_platform: "macos".to_owned(),
            kind: if exists { "macos_roblox_app" } else { "unregistered" }.to_owned(),
            display_name: if exists { "Roblox.app (macOS)" } else { "Roblox.app Not Found" }.to_owned(),
            executable_path: Some(path),
            launch_mode: state.platform_runtime.preferred_launcher_mode().to_owned(),
            cloned_slots: state.platform_runtime.cloned_slot_count(),
        }));
    }
    #[cfg(target_os = "linux")]
    {
        let sober = state.platform_runtime.is_sober_available();
        return Ok(SamCommandResponse::success(ProtocolHandlerDto {
            os_platform: "linux".to_owned(),
            kind: if sober { "sober_flatpak" } else { "xdg_open" }.to_owned(),
            display_name: if sober { "Sober (Flatpak)" } else { "System URI Handler (xdg-open)" }.to_owned(),
            executable_path: Some(if sober { "org.vinegarhq.Sober" } else { "xdg-open" }.to_owned()),
            launch_mode: state.platform_runtime.preferred_launcher_mode().to_owned(),
            cloned_slots: state.platform_runtime.list_sober_profiles().len(),
        }));
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = state;
        Ok(SamCommandResponse::success(ProtocolHandlerDto {
            os_platform: std::env::consts::OS.to_owned(),
            kind: "native_mobile".to_owned(),
            display_name: if cfg!(target_os = "ios") {
                "iOS URL Scheme (Single-Instance)".to_owned()
            } else {
                "Android Native Intent Bridge".to_owned()
            },
            executable_path: None,
            launch_mode: "native_mobile".to_owned(),
            cloned_slots: 0,
        }))
    }
}

/// Lists isolated Linux Sober `$HOME` profiles stored in `SAMData/linux_sober_profiles/`.
#[tauri::command]
pub async fn launcher_list_linux_sober_profiles(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<LinuxSoberProfileDto>>, ()> {
    #[cfg(target_os = "linux")]
    {
        let list = state
            .platform_runtime
            .list_sober_profiles()
            .into_iter()
            .map(|p| LinuxSoberProfileDto {
                profile_id: p.profile_id,
                path: p.path.display().to_string(),
                size_kb: p.size_kb,
                has_shared_assets: p.has_shared_assets,
            })
            .collect();
        return Ok(SamCommandResponse::success(list));
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = state;
        Ok(SamCommandResponse::success(Vec::new()))
    }
}

/// Deletes a single isolated Linux Sober profile directory by `profile_id`.
#[tauri::command]
pub async fn launcher_delete_linux_sober_profile(
    state: State<'_, SamAppState>,
    profile_id: String,
) -> Result<SamCommandResponse<bool>, ()> {
    #[cfg(target_os = "linux")]
    {
        return Ok(SamCommandResponse::from_result(
            state.platform_runtime.delete_sober_profile(&profile_id),
        ));
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (state, profile_id);
        Ok(SamCommandResponse::success(false))
    }
}

/// Removes cached macOS APFS cloned `Roblox.app` slots inside `SAMData/macos_instances/`.
#[tauri::command]
pub async fn launcher_cleanup_macos_slots(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<usize>, ()> {
    #[cfg(target_os = "macos")]
    {
        let res = state.platform_runtime.cleanup_cloned_slots();
        if let Ok(count) = res {
            state
                .record_audit(
                    AuditLevel::Info,
                    "launcher",
                    &format!("Cleaned {count} cached macOS APFS Roblox.app slot(s)"),
                )
                .await;
        }
        return Ok(SamCommandResponse::from_result(res));
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = state;
        Ok(SamCommandResponse::success(0))
    }
}
