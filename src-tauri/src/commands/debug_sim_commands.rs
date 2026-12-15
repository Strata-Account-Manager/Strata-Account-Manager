//! Opt-in Debug Lab simulation commands for Multi-Device Unpair mock peers and 7-method 2FA modal testing.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Populate live_session: None on synthetic Debug Lab PendingChallengeEntry.
//! - 1.0.1 (2026-12-15): Add cross-OS credential trigger detector (`!debugmode` + `activemode`/`deactivemode`) and atomic config persistence helper.
//! - 1.0.0 (2026-12-15): Split mock peer / remote disconnect simulator and 7-method 2FA challenge injector from debug_commands.rs.

use crate::commands::challenge_commands::PendingChallengeEntry;
use crate::commands::sync_runtime::emit_sync_event;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::config::ConfigValue;
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::remote::{DeviceKind, PairedPeerView};
use sam_core::roblox_api::pipeline::{
    ChallengeKind, ChallengeMethodOption, InteractiveChallengeSignal, TwoStepMediaType,
};
use sam_core::storage::VaultRepository;
use serde_json::json;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

fn require_debug(state: &SamAppState) -> Result<(), SamError> {
    if state.debug_mode_enabled.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(SamError::remote_unauthorized("Debug Lab mode is disabled. Enable Debug Mode first."))
    }
}

/// Detects the cross-OS credential trigger (`!debugmode` with `activemode` or `deactivemode`).
pub fn detect_debug_credential_command(username: &str, password: &str) -> Option<bool> {
    if !username.trim().eq_ignore_ascii_case("!debugmode") {
        return None;
    }
    let pw = password.trim();
    if pw.eq_ignore_ascii_case("activemode") {
        Some(true)
    } else if pw.eq_ignore_ascii_case("deactivemode") {
        Some(false)
    } else {
        None
    }
}

/// Detects a `!debugmode:activemode` / `!debugmode deactivemode` line in bulk account input.
pub fn detect_debug_bulk_command(raw_lines: &str) -> Option<bool> {
    for line in raw_lines.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() { continue; }
        let parts: Vec<&str> = if trimmed.contains(':') {
            trimmed.splitn(2, ':').collect()
        } else {
            trimmed.split_whitespace().collect()
        };
        if parts.len() >= 2
            && let Some(toggle) = detect_debug_credential_command(parts[0], parts[1])
        {
            return Some(toggle);
        }
    }
    None
}

/// Updates `debug_mode_enabled` in memory, persists `debug.mode_enabled` to `SAMData/config.toml`,
/// writes a redacted audit entry, and optionally emits `sam://debug-mode-reload` to the webview.
pub async fn apply_and_persist_debug_mode(
    app: Option<&AppHandle>,
    state: &SamAppState,
    enabled: bool,
    reason: &str,
    emit_reload: bool,
) {
    state.debug_mode_enabled.store(enabled, Ordering::Relaxed);
    {
        let mut cfg = state.config.write().await;
        let _ = cfg.set("debug.mode_enabled", ConfigValue::Boolean(enabled));
        let _ = cfg.save_toml_atomic(&state.data_dir.join("config.toml"));
    }
    state.record_audit(AuditLevel::Info, "debug_lab", reason).await;
    if emit_reload && let Some(handle) = app {
        let _ = handle.emit("sam://debug-mode-reload", enabled);
    }
}

/// Injects a synthetic Debug Lab mock peer (Active or DisconnectedByPeer) to test 2-way Unpair UI on 1 device.
#[tauri::command]
pub async fn debug_inject_mock_peer(
    app: AppHandle,
    state: State<'_, SamAppState>,
    peer_name: Option<String>,
    mobile: Option<bool>,
    disconnected_by_remote: Option<bool>,
) -> Result<SamCommandResponse<PairedPeerView>, ()> {
    if let Err(err) = require_debug(&state) { return Ok(SamCommandResponse::failure(err)); }
    let name = peer_name.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "[DEBUG] Test-Phone".to_owned());
    let kind = if mobile.unwrap_or(true) { DeviceKind::Mobile } else { DeviceKind::Desktop };
    let disc = disconnected_by_remote.unwrap_or(false);
    match state.device_sync.inject_debug_mock_peer(name.clone(), kind, disc) {
        Ok(view) => {
            emit_sync_event(&app, if disc { "disconnected_by_peer" } else { "paired" }, &name, None);
            Ok(SamCommandResponse::success(view))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Clears all synthetic Debug Lab mock peers and debug disconnect notices.
#[tauri::command]
pub async fn debug_clear_mock_peers(
    app: AppHandle,
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<usize>, ()> {
    if let Err(err) = require_debug(&state) { return Ok(SamCommandResponse::failure(err)); }
    match state.device_sync.clear_debug_mock_peers() {
        Ok(n) => {
            emit_sync_event(&app, "synced", "debug_clear", None);
            Ok(SamCommandResponse::success(n))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Pushes a synthetic 7-method 2FA challenge into the global challenge queue for UI/mobile modal verification.
#[tauri::command]
pub async fn debug_inject_mock_challenge(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Option<Uuid>,
) -> Result<SamCommandResponse<Uuid>, ()> {
    if let Err(err) = require_debug(&state) { return Ok(SamCommandResponse::failure(err)); }
    let (aid, uname, dname) = if let Some(id) = account_id
        && let Ok(store) = state.require_vault().await
        && let Ok(Some(rec)) = store.get(id).await
    {
        (rec.account_id, rec.username.clone(), rec.display_name.unwrap_or(rec.username))
    } else {
        (Uuid::new_v4(), "debug_demo_user".to_owned(), "Debug Demo Display".to_owned())
    };
    let pending_id = Uuid::new_v4();
    let methods = vec![
        ChallengeMethodOption { media_type: TwoStepMediaType::Authenticator, label: "Authenticator App (6-digit TOTP)".into(), requires_code_input: true, supports_send_code: false, requires_browser: false, is_primary: true },
        ChallengeMethodOption { media_type: TwoStepMediaType::Email, label: "Email Verification Code".into(), requires_code_input: true, supports_send_code: true, requires_browser: false, is_primary: false },
        ChallengeMethodOption { media_type: TwoStepMediaType::Sms, label: "SMS Verification Code".into(), requires_code_input: true, supports_send_code: true, requires_browser: false, is_primary: false },
        ChallengeMethodOption { media_type: TwoStepMediaType::RecoveryCode, label: "Backup Recovery Code".into(), requires_code_input: true, supports_send_code: false, requires_browser: false, is_primary: false },
        ChallengeMethodOption { media_type: TwoStepMediaType::CrossDevice, label: "Cross-Device Prompt".into(), requires_code_input: false, supports_send_code: false, requires_browser: true, is_primary: false },
        ChallengeMethodOption { media_type: TwoStepMediaType::Passkey, label: "Passkey (Face ID / Touch ID / Hello)".into(), requires_code_input: false, supports_send_code: false, requires_browser: true, is_primary: false },
        ChallengeMethodOption { media_type: TwoStepMediaType::SecurityKey, label: "Hardware Security Key (FIDO2)".into(), requires_code_input: false, supports_send_code: false, requires_browser: true, is_primary: false },
    ];
    let entry = PendingChallengeEntry {
        pending_id,
        account_id: aid,
        username: uname,
        display_name: dname,
        tool_id: "change_password".to_owned(),
        tool_params: json!({}),
        signal: InteractiveChallengeSignal {
            challenge_id: format!("debug-ch-{pending_id}"),
            inner_challenge_id: format!("debug-inner-{pending_id}"),
            raw_challenge_type: "twostepverification".to_owned(),
            kind: ChallengeKind::TwoStepVerification,
            action_type: "Generic".to_owned(),
            media_type: TwoStepMediaType::Authenticator,
            user_id: None,
            remember_device: false,
            account_id: Some(aid),
            reason: "[Debug Lab] Synthetic 7-method 2FA modal preview — click Dismiss to close.".to_owned(),
        },
        live_session: None,
        fallback_url: Some("https://www.roblox.com/my/account#!/security".to_owned()),
        available_methods: methods,
    };
    state.pending_challenges.write().await.push(entry);
    let _ = app.emit("sam://challenge-queue-updated", ());
    Ok(SamCommandResponse::success(pending_id))
}

#[cfg(test)]
mod tests {
    use super::{detect_debug_bulk_command, detect_debug_credential_command};

    #[test]
    fn detects_debug_credential_triggers_case_insensitively() {
        assert_eq!(detect_debug_credential_command("!debugmode", "activemode"), Some(true));
        assert_eq!(detect_debug_credential_command(" !DebugMode ", " ActiveMode "), Some(true));
        assert_eq!(detect_debug_credential_command("!debugmode", "deactivemode"), Some(false));
        assert_eq!(detect_debug_credential_command("!debugmode", "wrongpass"), None);
        assert_eq!(detect_debug_credential_command("normaluser", "activemode"), None);
    }

    #[test]
    fn detects_debug_bulk_triggers() {
        assert_eq!(detect_debug_bulk_command("!debugmode:activemode"), Some(true));
        assert_eq!(detect_debug_bulk_command("!debugmode deactivemode"), Some(false));
        assert_eq!(detect_debug_bulk_command("alice:secret123"), None);
    }
}
