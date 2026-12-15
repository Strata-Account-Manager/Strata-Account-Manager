//! Background RAM-faithful >20-day cookie refresh runtime and global passive cookie-rotation hook.
//!
//! Runs strictly while the encrypted vault is unlocked, leaves `< 20d` sessions untouched, honors
//! each account's `no_cookie_refresh` flag, enforces VPN-Jump Guard on unbound raw cookies, and
//! atomically persists any passive `Set-Cookie: .ROBLOSECURITY=...` rotation across all tools.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Change startup grace delay to 5 minutes (matching RAM), disable background auto_relogin by default, pass current exit country to VPN-Jump Guard, and install global PipelineSessionHooks passive Set-Cookie rotation persistence.
//! - 1.0.3 (2026-12-15): Align fallback default for maintenance.cookie_refresh_enabled with desktop-first cross-IP safety policy.
//! - 1.0.2 (2026-12-15): Emit sam://vault-updated and sync signal when background cookie refresh demotes failed/expired accounts as well as refreshed ones.
//! - 1.0.1 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.
//! - 1.0.0 (2026-12-14): Initial continuous background cookie refresh scheduler wired to SamAppState.

use crate::commands::sync_runtime::trigger_sync_signal;
use crate::state::SamAppState;
use sam_core::diagnostics::AuditLevel;
use sam_core::region::ProbeTransport;
use sam_core::storage::VaultRepository;
use sam_core::tools::CookieRefreshService;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

/// Installs the global passive `Set-Cookie: .ROBLOSECURITY=...` persistence callback on `pipeline`.
pub fn install_pipeline_rotation_hook(app: AppHandle, state: &SamAppState) {
    let vault_arc = Arc::clone(&state.vault);
    let audit = Arc::clone(&state.audit_logger);
    let hooks = state.pipeline.session_hooks();
    state
        .pipeline
        .session_hooks()
        .set_cookie_rotation_callback(Arc::new(move |account_id, fresh_cookie, companions| {
            let app_clone = app.clone();
            let vault_slot = Arc::clone(&vault_arc);
            let audit_clone = Arc::clone(&audit);
            let hooks_clone = Arc::clone(&hooks);
            tauri::async_runtime::spawn(async move {
                let Some(store) = vault_slot.read().await.clone() else { return };
                let Ok(Some(mut rec)) = store.get(account_id).await else { return };
                let changed = rec
                    .security_token
                    .as_ref()
                    .map(|c| c.expose_secret())
                    != Some(fresh_cookie.expose_secret());
                if !changed {
                    return;
                }
                rec.apply_fresh_cookie(fresh_cookie, None, &companions, None);
                hooks_clone.register_account(&rec);
                let uname = rec.username.clone();
                if store.upsert_atomic(rec).await.is_ok() {
                    let _ = audit_clone.log(
                        AuditLevel::Info,
                        "cookie_rotation",
                        &format!("Captured and persisted passive Roblox session cookie rotation for @{uname}"),
                        Some(account_id.to_string()),
                    );
                    let _ = app_clone.emit("sam://vault-updated", ());
                    if let Some(st) = app_clone.try_state::<SamAppState>() {
                        trigger_sync_signal(app_clone.clone(), &st, "passive_cookie_rotation");
                    }
                }
            });
        }));
}

/// Spawns the cooperative background >20-day cookie refresh loop driven by `ConfigRegistry`.
pub fn spawn_cookie_refresh_runtime(app: AppHandle, shutdown: CancellationToken) {
    if let Some(state) = app.try_state::<SamAppState>() {
        install_pipeline_rotation_hook(app.clone(), &state);
    }
    tauri::async_runtime::spawn(async move {
        // 5-minute startup grace delay matching RAM so opening SAM never touches fresh sessions.
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_secs(300)) => {}
        }

        loop {
            let interval_hours = if let Some(state) = app.try_state::<SamAppState>() {
                run_refresh_tick(&app, &state).await
            } else {
                6
            };

            let wait = Duration::from_secs(interval_hours.clamp(1, 168) * 3600);
            tokio::select! {
                _ = shutdown.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
            }
        }
    });
}

async fn run_refresh_tick(app: &AppHandle, state: &SamAppState) -> u64 {
    let (enabled, interval_hours, age_days, auto_relogin, auth_url, users_url) = {
        let cfg = state.config.read().await;
        let default_enabled = !cfg!(any(target_os = "android", target_os = "ios"));
        (
            cfg.get_bool("maintenance.cookie_refresh_enabled")
                .unwrap_or(default_enabled),
            cfg.get_i64("maintenance.cookie_refresh_interval_hours")
                .unwrap_or(6)
                .max(1) as u64,
            cfg.get_i64("maintenance.cookie_refresh_age_days")
                .unwrap_or(20)
                .max(1) as u64,
            cfg.get_bool("maintenance.auto_relogin_on_401").unwrap_or(false),
            cfg.get_str("roblox.auth_base_url")
                .unwrap_or("https://auth.roblox.com")
                .to_owned(),
            cfg.get_str("roblox.users_base_url")
                .unwrap_or("https://users.roblox.com")
                .to_owned(),
        )
    };

    if !enabled {
        return interval_hours;
    }
    let Ok(store) = state.require_vault().await else {
        return interval_hours;
    };
    let current_country = state
        .vietnam_guard
        .current_country_code(&ProbeTransport::Direct)
        .await;

    let svc = CookieRefreshService::new(auth_url, users_url);
    let report = svc
        .run_cycle_with_country(
            &state.pipeline,
            store.as_ref(),
            Some(state.audit_logger.as_ref()),
            age_days,
            auto_relogin,
            current_country.as_deref(),
        )
        .await;

    if report.refreshed > 0 || report.failed > 0 {
        let _ = app.emit("sam://vault-updated", ());
        trigger_sync_signal(app.clone(), state, "cookie_refresh");
    }
    interval_hours
}
