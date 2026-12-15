//! Background continuous cookie refresh runtime loop (default 6-hour interval, 20-day age threshold).
//!
//! Runs strictly while the encrypted vault is unlocked, honors each account's `no_cookie_refresh`
//! flag, emits `sam://vault-updated` when sessions refresh, and stops cleanly on app exit.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Align fallback default for maintenance.cookie_refresh_enabled with desktop-first cross-IP safety policy.
//! - 1.0.2 (2026-12-15): Emit sam://vault-updated and sync signal when background cookie refresh demotes failed/expired accounts as well as refreshed ones.
//! - 1.0.1 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.
//! - 1.0.0 (2026-12-14): Initial continuous background cookie refresh scheduler wired to SamAppState.

use crate::commands::sync_runtime::trigger_sync_signal;
use crate::state::SamAppState;
use sam_core::tools::CookieRefreshService;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

/// Spawns the cooperative background cookie refresh loop driven by `ConfigRegistry`.
pub fn spawn_cookie_refresh_runtime(app: AppHandle, shutdown: CancellationToken) {
    tauri::async_runtime::spawn(async move {
        // Short startup grace delay before first check.
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_secs(45)) => {}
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
            cfg.get_bool("account.auto_refresh_expired_cookies").unwrap_or(true),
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

    let svc = CookieRefreshService::new(auth_url, users_url);
    let report = svc
        .run_cycle(
            &state.pipeline,
            store.as_ref(),
            Some(state.audit_logger.as_ref()),
            age_days,
            auto_relogin,
        )
        .await;

    if report.refreshed > 0 || report.failed > 0 {
        let _ = app.emit("sam://vault-updated", ());
        trigger_sync_signal(app.clone(), state, "cookie_refresh");
    }
    interval_hours
}
