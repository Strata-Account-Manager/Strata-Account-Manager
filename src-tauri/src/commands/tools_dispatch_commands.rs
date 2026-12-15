//! Single-account Tauri IPC dispatcher delegating cleanly to `tool_executor` for all 26 tools.
//!
//! @version 1.0.6
//! Changelog:
//! - 1.0.6 (2026-12-16): Update module header tool count to 26 built-in tools.
//! - 1.0.5 (2026-12-15): Trigger instant multi-device sync signal after single-account tool execution updates account state.
//! - 1.0.4 (2026-12-14): Emit sam://vault-updated after single tool execution so updated statuses, display names, Robux, or expired 401 flags sync immediately.
//! - 1.0.3 (2026-12-14): Queue any Roblox 2FA/challenge into SamAppState::pending_challenges via capture_pending_challenge_if_any.
//! - 1.0.2 (2026-12-14): Delegate all canonical ToolRegistry IDs to tool_executor.rs with Vietnam override forwarding.
//! - 1.0.1 (2026-12-13): Align AddOrChangeMailTool, CreateGamepassTool, BuyGamepassTool, and GetCookiesTool call signatures.
//! - 1.0.0 (2026-12-13): Initial tools_dispatch_commands executing single-account tools.

use crate::commands::challenge_commands::capture_pending_challenge_if_any;
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::tool_executor::{ToolEndpoints, execute_tool_for_account, extract_override_token};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::storage::VaultRepository;
use sam_core::tools::ToolOutcome;
use serde_json::Value;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Executes any of the 25 built-in tools on `account_id` using canonical `tool_id` and JSON `params`.
#[tauri::command]
pub async fn tools_execute_single(
    app: AppHandle,
    state: State<'_, SamAppState>,
    tool_id: String,
    account_id: Uuid,
    params: Value,
) -> Result<SamCommandResponse<ToolOutcome>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let mut rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(
                "Account not found",
            )));
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let ep = {
        let cfg = state.config.read().await;
        ToolEndpoints::from_config(&cfg)
    };
    let override_token = extract_override_token(&params);
    let outcome = execute_tool_for_account(
        tool_id.trim(),
        &state.pipeline,
        &store,
        Some(state.audit_logger.as_ref()),
        &ep,
        &mut rec,
        &params,
        override_token,
    )
    .await;
    let outcome = capture_pending_challenge_if_any(
        tool_id.trim(),
        &state.pipeline,
        &ep,
        &rec,
        &params,
        &state.pending_challenges,
        outcome,
    )
    .await;

    let _ = app.emit("sam://vault-updated", ());
    trigger_sync_signal(app, &state, "single_tool");
    Ok(SamCommandResponse::success(outcome))
}
