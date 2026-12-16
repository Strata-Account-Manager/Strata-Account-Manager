//! Typed Tauri IPC commands for sequential batch game launching (with live progress + Cancel).
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Extract OS protocol handler and macOS/Linux slot commands into launcher_platform_commands.rs.
//! - 1.0.0 (2026-12-16): Initial launcher_batch_commands wiring BatchLaunchCoordinator and TrackerIdGuard.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::launcher::{BatchLaunchSummary, LaunchTarget};
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::launcher::{
    BatchLaunchCoordinator, BatchLaunchProgressEvent, LaunchRequest, TrackerIdGuard,
};
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::roblox_api::auth::AuthTicketClient;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::security::SecretString;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::storage::VaultRepository;
use serde::Deserialize;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use std::path::PathBuf;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use std::sync::Arc;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use tauri::Emitter;
use tauri::{AppHandle, State};
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use tokio::sync::mpsc;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Single queued account + destination pair for sequential batch launching.
#[derive(Debug, Clone, Deserialize)]
pub struct BatchLaunchItemInput {
    /// Target account UUID inside the unlocked vault.
    pub account_id: Uuid,
    /// Resolved Roblox destination (Place, Job, PrivateServer, FollowUser, ShareLinkFallback, AppHome).
    pub target: LaunchTarget,
}

/// Launches one or more accounts sequentially with configurable delay, fresh per-account AuthTickets,
/// live `sam://batch-launch-progress` events, and cooperative cancellation.
#[tauri::command]
pub async fn launcher_launch_batch(
    app: AppHandle,
    state: State<'_, SamAppState>,
    items: Vec<BatchLaunchItemInput>,
    delay_ms: Option<u64>,
    preferred_executable: Option<String>,
) -> Result<SamCommandResponse<BatchLaunchSummary>, ()> {
    if items.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Select at least one authenticated account to launch",
        )));
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (app, state, delay_ms, preferred_executable);
        return Ok(SamCommandResponse::failure(SamError::platform_unsupported(
            "Sequential batch launching is only available on desktop platforms",
        )));
    }

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let store = match state.require_vault().await {
            Ok(s) => s,
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        };

        // Ensure all vault accounts have distinct canonical 12-digit BrowserTrackerIDs before launching.
        if let Ok(mut all_records) = store.list().await {
            let repaired_ids = TrackerIdGuard::ensure_unique_tracker_ids(&mut all_records);
            for rid in repaired_ids {
                if let Some(fixed) = all_records.iter().find(|r| r.account_id == rid) {
                    let _ = store.upsert_atomic(fixed.clone()).await;
                }
            }
        }

        let (cfg_delay_ms, auth_url) = {
            let cfg = state.config.read().await;
            let d = cfg.get_i64("launch.batch_join_delay_ms").unwrap_or(8_000).clamp(0, 60_000) as u64;
            let u = cfg.get_str("roblox.auth_base_url").unwrap_or("https://auth.roblox.com").to_owned();
            (d, u)
        };
        let effective_delay_ms = if items.len() <= 1 {
            0
        } else {
            delay_ms.unwrap_or(cfg_delay_ms).clamp(1_000, 60_000)
        };

        // Cancel any lingering previous batch launch token and install a fresh one.
        let cancel = CancellationToken::new();
        {
            let mut slot = state.active_batch_launch_cancel.write().await;
            if let Some(prev) = slot.replace(cancel.clone()) {
                prev.cancel();
            }
        }

        let mut queued = Vec::with_capacity(items.len());
        for item in items {
            let label = match store.get(item.account_id).await {
                Ok(Some(rec)) => rec.username,
                _ => format!("Account {}", &item.account_id.to_string()[..8]),
            };
            queued.push((item.account_id, label, item));
        }

        let (tx, mut rx) = mpsc::channel::<BatchLaunchProgressEvent>(32);
        let app_for_events = app.clone();
        let forwarder = tauri::async_runtime::spawn(async move {
            while let Some(ev) = rx.recv().await {
                let _ = app_for_events.emit("sam://batch-launch-progress", &ev);
            }
        });

        let pref_exe = preferred_executable
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        let pipeline = Arc::clone(&state.pipeline);
        let store_for_factory = Arc::clone(&store);
        let skip_ticket_for_sober = cfg!(target_os = "linux");

        let summary = BatchLaunchCoordinator::run_sequential_with_factory(
            Arc::clone(&state.platform_runtime),
            queued,
            effective_delay_ms,
            cancel,
            Some(tx),
            move |item| {
                let store_ref = Arc::clone(&store_for_factory);
                let pipe_ref = Arc::clone(&pipeline);
                let auth_base = auth_url.clone();
                let exe_override = pref_exe.clone();
                async move {
                    let rec = store_ref
                        .get(item.account_id)
                        .await?
                        .ok_or_else(|| SamError::invalid_input("Account not found in vault"))?;
                    rec.require_authenticated_live("Join Game")?;

                    let needs_ticket = !skip_ticket_for_sober
                        && !matches!(item.target, LaunchTarget::ShareLinkFallback { .. });
                    let ticket = if needs_ticket {
                        AuthTicketClient::new(auth_base)
                            .request_ticket(&pipe_ref, &rec)
                            .await?
                    } else {
                        SecretString::new(String::new())
                    };

                    Ok(LaunchRequest {
                        account_id: rec.account_id,
                        username: rec.username,
                        alias: (!rec.alias.is_empty()).then_some(rec.alias),
                        auth_ticket: ticket,
                        browser_tracker_id: rec.browser_tracker_id,
                        target: item.target,
                        channel: rec.preferred_channel,
                        preferred_executable: exe_override,
                        locale: "en_us".to_owned(),
                    })
                }
            },
        )
        .await;

        let _ = forwarder.await;
        *state.active_batch_launch_cancel.write().await = None;

        // Update activity timestamps atomically for every succeeded account.
        let now = chrono::Utc::now();
        for item in &summary.items {
            if item.handle.is_some()
                && let Ok(Some(mut rec)) = store.get(item.account_id).await
            {
                rec.last_used_utc = Some(now);
                rec.last_checked_utc = Some(now);
                let _ = store.upsert_atomic(rec).await;
            }
        }

        state
            .record_audit(
                AuditLevel::Info,
                "launcher",
                &format!(
                    "Batch launch finished: {}/{} succeeded, {} failed, cancelled={} (delay {}ms)",
                    summary.succeeded, summary.total, summary.failed, summary.cancelled, effective_delay_ms
                ),
            )
            .await;

        Ok(SamCommandResponse::success(summary))
    }
}

/// Immediately cancels any in-flight sequential batch game launch.
#[tauri::command]
pub async fn launcher_cancel_batch(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<bool>, ()> {
    let mut slot = state.active_batch_launch_cancel.write().await;
    if let Some(token) = slot.take() {
        token.cancel();
        state
            .record_audit(AuditLevel::Warn, "launcher", "User cancelled active batch game launch")
            .await;
        return Ok(SamCommandResponse::success(true));
    }
    Ok(SamCommandResponse::success(false))
}
