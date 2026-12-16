//! Typed Tauri commands for configuration, Mobile Companion QR pairing, Loopback API, Notch window, and audit logs.
//!
//! @version 1.0.6
//! Changelog:
//! - 1.0.6 (2026-12-16): Live-sync `launch.windows_launch_mode` changes into WindowsPlatformRuntime.
//! - 1.0.5 (2026-12-15): Live-sync network.respect_system_proxy changes into ReqwestTransportFactory and VietnamLoginGuard and invalidate cached Geo-IP state.
//! - 1.0.4 (2026-12-14): Gate desktop-only Floating Notch window creation behind #[cfg(desktop)] for clean Android/iOS mobile builds.
//! - 1.0.3 (2026-12-13): Extract desktop integration commands (autostart, external browser discovery) into desktop_integration_commands.rs.
//! - 1.0.2 (2026-12-13): Add Start with Windows autostart commands and external browser discovery command.
//! - 1.0.1 (2026-12-13): Align AuditLogEntry and RwLock ConfigRegistry methods with sam-core.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::config::ConfigValue;
use sam_core::diagnostics::{AuditLevel, AuditLogEntry};
use sam_core::remote::{
    LocalLoopbackApiServer, LoopbackApiConfig, LoopbackApiPermissions, LoopbackApiState,
    QrPairingPayload,
};
use sam_core::security::SecretString;
use sam_core::storage::VaultRepository;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, State};
#[cfg(desktop)]
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

/// High-level runtime summary displayed in the header and Settings overview.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeSummaryDto {
    /// Official product display name.
    pub app_name: String,
    /// Official abbreviation (`SAM`).
    pub app_abbreviation: String,
    /// Core semantic version string.
    pub version: String,
    /// Active operating system identifier (`windows`, `macos`, `linux`, `mobile`).
    pub os_platform: String,
    /// Resolved portable or OS data directory path.
    pub data_dir: String,
    /// True while the local loopback HTTP API is running.
    pub loopback_api_running: bool,
    /// Bound `127.0.0.1:<port>` address when loopback API is running.
    pub loopback_api_addr: Option<String>,
    /// True while the floating desktop status notch window is visible.
    pub notch_visible: bool,
}

/// Configuration key-value row displayed in Settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigItemDto {
    /// Canonical dotted key.
    pub key: String,
    /// Human-readable English description.
    pub description: String,
    /// Serialized JSON representation of the current value.
    pub value: serde_json::Value,
    /// True if immutable brand/system constant.
    pub immutable: bool,
}

/// Returns high-level runtime metadata for header and Settings display.
#[tauri::command]
pub async fn system_get_runtime_summary(
    app: AppHandle,
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<RuntimeSummaryDto>, ()> {
    let loopback_guard = state.loopback_server.read().await;
    let (running, addr) = match loopback_guard.as_ref() {
        Some(srv) => (true, Some(srv.local_addr().to_string())),
        None => (false, None),
    };
    #[cfg(desktop)]
    let notch_visible = app.get_webview_window("floating_notch").is_some();
    #[cfg(not(desktop))]
    let notch_visible = {
        let _ = app;
        false
    };

    Ok(SamCommandResponse::success(RuntimeSummaryDto {
        app_name: sam_core::APP_NAME.to_owned(),
        app_abbreviation: sam_core::APP_ABBREVIATION.to_owned(),
        version: sam_core::CORE_VERSION.to_owned(),
        os_platform: std::env::consts::OS.to_owned(),
        data_dir: state.data_dir.display().to_string(),
        loopback_api_running: running,
        loopback_api_addr: addr,
        notch_visible,
    }))
}

/// Lists all registered configuration keys and current values from `ConfigRegistry`.
#[tauri::command]
pub async fn system_get_config_entries(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<ConfigItemDto>>, ()> {
    let cfg = state.config.read().await;
    let mut items = Vec::new();
    for desc in cfg.descriptors() {
        let current = cfg
            .get(desc.key)
            .cloned()
            .unwrap_or_else(|_| desc.default_value.clone());
        let json_val = match current {
            ConfigValue::Boolean(b) => serde_json::Value::Bool(b),
            ConfigValue::Integer(i) => serde_json::Value::from(i),
            ConfigValue::String(s) => serde_json::Value::String(s),
        };
        items.push(ConfigItemDto {
            key: desc.key.to_owned(),
            description: desc.description.to_owned(),
            value: json_val,
            immutable: desc.immutable,
        });
    }
    Ok(SamCommandResponse::success(items))
}

/// Updates a configuration key in `ConfigRegistry` and persists atomically to `config.toml`.
#[tauri::command]
pub async fn system_set_config_value(
    state: State<'_, SamAppState>,
    key: String,
    value: serde_json::Value,
) -> Result<SamCommandResponse<bool>, ()> {
    let bool_val = value.as_bool();
    let typed = if let Some(b) = bool_val {
        ConfigValue::Boolean(b)
    } else if let Some(i) = value.as_i64() {
        ConfigValue::Integer(i)
    } else if let Some(s) = value.as_str() {
        ConfigValue::String(s.to_owned())
    } else {
        return Ok(SamCommandResponse::failure(sam_core::error::SamError::config("Unsupported configuration value type")));
    };

    let mut cfg = state.config.write().await;
    if let Err(err) = cfg.set(&key, typed) { return Ok(SamCommandResponse::failure(err)); }
    if let Err(err) = cfg.save_toml_atomic(&state.data_dir.join("config.toml")) { return Ok(SamCommandResponse::failure(err)); }
    drop(cfg);
    if key == "network.respect_system_proxy"
        && let Some(enabled) = bool_val
    {
        state.transport_factory.set_respect_system_proxy(enabled);
        state.vietnam_guard.set_respect_system_proxy(enabled);
        state.vietnam_guard.invalidate_all();
    }
    #[cfg(target_os = "windows")]
    if key == "launch.windows_launch_mode"
        && let Some(mode) = value.as_str()
    {
        state.platform_runtime.set_direct_exe_mode(mode.eq_ignore_ascii_case("direct_exe"));
    }
    Ok(SamCommandResponse::success(true))
}

/// Generates a one-time QR pairing payload (`X25519` + 6-digit PIN) for Mobile Companion.
#[tauri::command]
pub async fn system_create_mobile_pairing_qr(state: State<'_, SamAppState>, ttl_seconds: Option<i64>) -> Result<SamCommandResponse<QrPairingPayload>, ()> {
    Ok(SamCommandResponse::from_result(state.companion_server.create_pairing_offer(ttl_seconds.unwrap_or(180))))
}

/// Lists all currently paired mobile companion devices.
#[tauri::command]
pub async fn system_list_paired_devices(state: State<'_, SamAppState>) -> Result<SamCommandResponse<Vec<(Uuid, String)>>, ()> {
    Ok(SamCommandResponse::success(state.companion_server.list_paired_devices()))
}

/// Revokes a paired mobile companion session immediately.
#[tauri::command]
pub async fn system_revoke_paired_device(state: State<'_, SamAppState>, session_id: Uuid) -> Result<SamCommandResponse<bool>, ()> {
    Ok(SamCommandResponse::success(state.companion_server.revoke_device(session_id)))
}

/// Starts or stops the hardened `127.0.0.1` loopback HTTP API server.
#[tauri::command]
pub async fn system_toggle_loopback_api(
    state: State<'_, SamAppState>,
    enabled: bool,
    port: Option<u16>,
    bearer_token: Option<String>,
    permissions: Option<LoopbackApiPermissions>,
) -> Result<SamCommandResponse<Option<String>>, ()> {
    let mut slot = state.loopback_server.write().await;
    if !enabled {
        if let Some(srv) = slot.take() {
            srv.shutdown().await;
        }
        state
            .record_audit(AuditLevel::Info, "remote", "Local loopback API stopped")
            .await;
        return Ok(SamCommandResponse::success(None));
    }

    if let Some(prev) = slot.take() {
        prev.shutdown().await;
    }

    let token_str = bearer_token
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
    let mut cfg = LoopbackApiConfig::with_token(port.unwrap_or(7963), SecretString::new(token_str));
    cfg.enabled = true;
    if let Some(perms) = permissions {
        cfg.permissions = perms;
    }

    let accounts = match state.vault.read().await.as_ref() {
        Some(store) => store.list().await.unwrap_or_default(),
        None => Vec::new(),
    };

    let api_state = Arc::new(LoopbackApiState::new(cfg, accounts));
    match LocalLoopbackApiServer::start(api_state).await {
        Ok(srv) => {
            let addr = srv.local_addr().to_string();
            *slot = Some(srv);
            state
                .record_audit(
                    AuditLevel::Info,
                    "remote",
                    &format!("Local loopback API started on http://{addr}"),
                )
                .await;
            Ok(SamCommandResponse::success(Some(addr)))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Toggles the lightweight borderless Floating Desktop Status Notch window.
#[tauri::command]
pub async fn system_toggle_floating_notch(
    app: AppHandle,
    visible: bool,
) -> Result<SamCommandResponse<bool>, ()> {
    #[cfg(not(desktop))]
    {
        let _ = (app, visible);
        return Ok(SamCommandResponse::failure(
            sam_core::error::SamError::platform_unsupported(
                "Floating Status Notch is only available on desktop platforms",
            ),
        ));
    }

    #[cfg(desktop)]
    {
        if !visible {
            if let Some(win) = app.get_webview_window("floating_notch") {
                let _ = win.close();
            }
            return Ok(SamCommandResponse::success(false));
        }

        if let Some(existing) = app.get_webview_window("floating_notch") {
            let _ = existing.show();
            return Ok(SamCommandResponse::success(true));
        }

        let built = WebviewWindowBuilder::new(
            &app,
            "floating_notch",
            WebviewUrl::App(std::path::PathBuf::from("notch.html")),
        )
        .title("SAM Status Notch")
        .inner_size(360.0, 148.0)
        .decorations(false)
        .always_on_top(true)
        .resizable(false)
        .skip_taskbar(true)
        .build();

        match built {
            Ok(_) => Ok(SamCommandResponse::success(true)),
            Err(err) => Ok(SamCommandResponse::failure(
                sam_core::error::SamError::process_launch(format!(
                    "Failed creating floating status notch window: {err}"
                )),
            )),
        }
    }
}

/// Returns recent redacted audit log entries for the Live Console view.
#[tauri::command]
pub async fn system_get_recent_audit_logs(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<AuditLogEntry>>, ()> {
    Ok(SamCommandResponse::success(
        state.recent_logs.read().await.clone(),
    ))
}
