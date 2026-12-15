//! Typed Tauri commands for client channel discovery, multi-instance, 773-Fix, FastFlags, and launching.
//!
//! @version 1.0.7
//! Changelog:
//! - 1.0.7 (2026-12-15): Compact boilerplate cfg arms in launcher_commands so file stays comfortably below 300 lines.
//! - 1.0.6 (2026-12-15): Support 5-OS Deep Link dispatch (`ShareLinkFallback` on desktop, `dispatch_uri`/`fallback_uri` on Android & iOS with package selection).
//! - 1.0.5 (2026-12-15): Update last_used_utc atomically on successful game launches to track rolling session activity.
//! - 1.0.4 (2026-12-14): Block game launching (`launcher_launch_account`) on failed, unverified, or cookie-less accounts via require_authenticated_live.
//! - 1.0.3 (2026-12-14): Enable cross-platform FastFlags patching on Windows, macOS, and Linux via sam_core::launcher::FastFlagsPatcher.
//! - 1.0.2 (2026-12-14): Persist Multi-Instance and 773-Fix toggle states atomically to portable SAMData/config.toml.
//! - 1.0.1 (2026-12-13): Align AuthTicketClient::request_ticket and RwLock ConfigRegistry access.
//! - 1.0.0 (2026-12-13): Initial launcher_commands wired to native PlatformClientRuntime and BatchLaunchCoordinator.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::config::ConfigValue;
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::launcher::{
    ClientChannelInfo, LaunchTarget, MultiInstanceStatus, RunningSessionInfo, WindowRect,
};
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::launcher::{LaunchRequest, PlatformClientRuntime};
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::roblox_api::auth::AuthTicketClient;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::security::SecretString;
use sam_core::storage::VaultRepository;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::State;
use uuid::Uuid;

/// Launch preview or execution result returned to the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchOutcomeDto {
    /// Target account identifier.
    pub account_id: Uuid,
    /// Username launched.
    pub username: String,
    /// OS process ID (`0` if preview-only).
    pub pid: u32,
    /// Effective client channel label.
    pub channel_label: String,
    /// Ticket-redacted URI preview.
    pub redacted_uri_preview: String,
    /// Optional mobile deep-link URI (`intent://` on Android, `roblox://` on iOS) for shell execution.
    #[serde(default)]
    pub dispatch_uri: Option<String>,
    /// Optional secondary fallback URI (`roblox://` or HTTPS Universal Link).
    #[serde(default)]
    pub fallback_uri: Option<String>,
}

/// Discovers installed Roblox client channels (Official, Bloxstrap, Fishstrap, Sober, Custom).
#[tauri::command]
pub async fn launcher_discover_channels(state: State<'_, SamAppState>) -> Result<SamCommandResponse<Vec<ClientChannelInfo>>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    { Ok(SamCommandResponse::success(state.platform_runtime.discover_client_channels())) }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    { let _ = state; Ok(SamCommandResponse::success(Vec::new())) }
}

async fn persist_launch_bool(state: &SamAppState, key: &str, enabled: bool) {
    let mut cfg = state.config.write().await;
    if cfg.set(key, ConfigValue::Boolean(enabled)).is_ok() {
        let _ = cfg.save_toml_atomic(&state.data_dir.join("config.toml"));
    }
}

/// Enables or disables native multi-instance support (opt-in, default disabled).
#[tauri::command]
pub async fn launcher_set_multi_instance(state: State<'_, SamAppState>, enabled: bool) -> Result<SamCommandResponse<MultiInstanceStatus>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let res = state.platform_runtime.set_multi_instance(enabled);
        if res.is_ok() {
            persist_launch_bool(&state, "launch.multi_instance_enabled", enabled).await;
            state.record_audit(AuditLevel::Info, "launcher", &format!("Multi-instance mode set to {enabled} (saved to SAMData/config.toml)")).await;
        }
        Ok(SamCommandResponse::from_result(res))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (state, enabled);
        Ok(SamCommandResponse::failure(SamError::platform_unsupported("Multi-instance is only supported on desktop platforms")))
    }
}

/// Returns current native multi-instance lock status.
#[tauri::command]
pub async fn launcher_multi_instance_status(state: State<'_, SamAppState>) -> Result<SamCommandResponse<MultiInstanceStatus>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    { Ok(SamCommandResponse::success(state.platform_runtime.multi_instance_status())) }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = state;
        Ok(SamCommandResponse::success(MultiInstanceStatus { supported: false, enabled: false, singleton_guard_active: false, closed_remote_handles: 0 }))
    }
}

/// Enables or disables the exclusive `RobloxCookies.dat` lock guard (error 773 mitigation).
#[tauri::command]
pub async fn launcher_set_cookies_773_lock(state: State<'_, SamAppState>, enabled: bool) -> Result<SamCommandResponse<bool>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let res = state.platform_runtime.set_cookies_773_lock(enabled);
        if res.is_ok() { persist_launch_bool(&state, "launch.cookies_773_lock_enabled", enabled).await; }
        Ok(SamCommandResponse::from_result(res))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    { let _ = (state, enabled); Ok(SamCommandResponse::success(false)) }
}

/// Lists active Roblox client sessions running on the host OS.
#[tauri::command]
pub async fn launcher_list_running_sessions(state: State<'_, SamAppState>) -> Result<SamCommandResponse<Vec<RunningSessionInfo>>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    { Ok(SamCommandResponse::from_result(state.platform_runtime.list_running_sessions())) }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    { let _ = state; Ok(SamCommandResponse::success(Vec::new())) }
}

/// Tiles running Roblox client windows across the provided monitor rectangles.
#[tauri::command]
pub async fn launcher_arrange_windows(state: State<'_, SamAppState>, monitors: Vec<WindowRect>) -> Result<SamCommandResponse<usize>, ()> {
    let effective = if monitors.is_empty() {
        vec![WindowRect { x: 0, y: 0, width: 1920, height: 1040 }]
    } else {
        monitors
    };
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    { Ok(SamCommandResponse::from_result(state.platform_runtime.arrange_windows(&effective))) }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    { let _ = (state, effective); Ok(SamCommandResponse::success(0)) }
}

/// Atomically merges FPS cap and custom FastFlags into `ClientSettings/ClientAppSettings.json`.
#[tauri::command]
pub async fn launcher_patch_fast_flags(
    client_settings_dir: String,
    target_fps: Option<u32>,
    custom_flags: BTreeMap<String, serde_json::Value>,
) -> Result<SamCommandResponse<String>, ()> {
    let dir = PathBuf::from(client_settings_dir);
    let res = sam_core::launcher::FastFlagsPatcher::apply(&dir, target_fps, &custom_flags)
        .map(|p| p.display().to_string());
    Ok(SamCommandResponse::from_result(res))
}

/// Launches a single account into `target` using the native 5-OS launch adapter.
#[tauri::command]
pub async fn launcher_launch_account(
    state: State<'_, SamAppState>,
    account_id: Uuid,
    target: LaunchTarget,
    preferred_executable: Option<String>,
    android_package: Option<String>,
) -> Result<SamCommandResponse<LaunchOutcomeDto>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let mut rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Err(err) = rec.require_authenticated_live("Join Game") {
        return Ok(SamCommandResponse::failure(err));
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = preferred_executable;
        let dispatch = match sam_platform_mobile::build_mobile_deep_link_dispatch(
            &target,
            android_package.as_deref(),
            cfg!(target_os = "ios"),
        ) {
            Ok(d) => d,
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        };
        rec.last_used_utc = Some(chrono::Utc::now());
        rec.last_checked_utc = Some(chrono::Utc::now());
        let _ = store.upsert_atomic(rec.clone()).await;
        let channel = dispatch.android_package.unwrap_or(dispatch.target_os);
        state
            .record_audit(
                AuditLevel::Info,
                "launcher",
                &format!("Built mobile deep link for @{} via {channel}", rec.username),
            )
            .await;
        return Ok(SamCommandResponse::success(LaunchOutcomeDto {
            account_id,
            username: rec.username,
            pid: 0,
            channel_label: channel,
            redacted_uri_preview: dispatch.primary_uri.clone(),
            dispatch_uri: Some(dispatch.primary_uri),
            fallback_uri: Some(dispatch.fallback_uri),
        }));
    }

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let _ = android_package;
        let ticket = if matches!(target, LaunchTarget::ShareLinkFallback { .. }) {
            SecretString::new(String::new())
        } else {
            let auth_url = state
                .config
                .read()
                .await
                .get_str("roblox.auth_base_url")
                .unwrap_or("https://auth.roblox.com")
                .to_owned();
            match AuthTicketClient::new(auth_url).request_ticket(&state.pipeline, &rec).await {
                Ok(t) => t,
                Err(err) => return Ok(SamCommandResponse::failure(err)),
            }
        };
        let req = LaunchRequest {
            account_id,
            username: rec.username.clone(),
            alias: (!rec.alias.is_empty()).then(|| rec.alias.clone()),
            auth_ticket: ticket,
            browser_tracker_id: rec.browser_tracker_id.clone(),
            target,
            channel: rec.preferred_channel.clone(),
            preferred_executable: preferred_executable.filter(|s| !s.trim().is_empty()).map(PathBuf::from),
            locale: "en_us".to_owned(),
        };
        match state.platform_runtime.launch_session(&req).await {
            Ok(handle) => {
                rec.last_used_utc = Some(chrono::Utc::now());
                rec.last_checked_utc = Some(chrono::Utc::now());
                let _ = store.upsert_atomic(rec.clone()).await;
                state
                    .record_audit(
                        AuditLevel::Info,
                        "launcher",
                        &format!("Launched @{} via {} (PID {})", rec.username, handle.channel_label, handle.pid),
                    )
                    .await;
                Ok(SamCommandResponse::success(LaunchOutcomeDto {
                    account_id,
                    username: rec.username,
                    pid: handle.pid,
                    channel_label: handle.channel_label,
                    redacted_uri_preview: handle.redacted_uri_preview,
                    dispatch_uri: None,
                    fallback_uri: None,
                }))
            }
            Err(err) => Ok(SamCommandResponse::failure(err)),
        }
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "linux",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        let _ = (target, preferred_executable, android_package);
        Ok(SamCommandResponse::failure(SamError::platform_unsupported(
            "No launch adapter registered for this target OS",
        )))
    }
}
