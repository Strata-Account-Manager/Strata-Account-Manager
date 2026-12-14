//! Typed Tauri commands for the global interactive 2FA / Challenge Queue & Tool Replay system.
//!
//! Enables ANY tool (Change Password, Buy/Create Gamepass, Add Mail, etc.) to pause on a Roblox
//! 2SV/challenge, display the exact methods enabled on that account (`@username` + `display_name`),
//! verify user input, call `/challenge/v1/continue`, and automatically replay the original tool.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.
//! - 1.0.0 (2026-12-14): Initial challenge_commands exposing list, send_code, submit_and_replay, and dismiss.

use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::tool_executor::{ToolEndpoints, execute_tool_for_account, extract_override_token};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::roblox_api::pipeline::{
    ChallengeMethodOption, InteractiveChallengeService, InteractiveChallengeSignal,
    TwoStepMediaType,
};
use sam_core::storage::VaultRepository;
use sam_core::tools::ToolOutcome;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Full server-side context held in memory for a pending interactive Roblox challenge.
#[derive(Debug, Clone)]
pub struct PendingChallengeEntry {
    /// Unique queue identifier passed between UI and backend.
    pub pending_id: Uuid,
    /// Target account UUID.
    pub account_id: Uuid,
    /// Account username shown in the verification modal header.
    pub username: String,
    /// Account display name shown alongside username.
    pub display_name: String,
    /// Canonical tool identifier that triggered this challenge.
    pub tool_id: String,
    /// Original JSON tool parameters needed to replay after verification.
    pub tool_params: Value,
    /// Raw challenge signal captured from `RobloxHttpPipeline`.
    pub signal: InteractiveChallengeSignal,
    /// Optional fallback Roblox web URL (for browser-only Passkey/SecurityKey/CAPTCHA).
    pub fallback_url: Option<String>,
    /// Verified list of methods supported by this specific account.
    pub available_methods: Vec<ChallengeMethodOption>,
}

/// Secret-free DTO serialized to the frontend Interactive Challenge Queue modal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingChallengeDto {
    /// Unique pending challenge identifier.
    pub pending_id: Uuid,
    /// Target account UUID.
    pub account_id: Uuid,
    /// Account username (`@username`).
    pub username: String,
    /// Account display name (or username fallback).
    pub display_name: String,
    /// Tool ID that requested verification.
    pub tool_id: String,
    /// Human-readable English explanation.
    pub reason: String,
    /// Roblox `actionType` (e.g., `PasswordChange`, `Generic`).
    pub action_type: String,
    /// Optional fallback URL for browser-based verification.
    pub fallback_url: Option<String>,
    /// Enabled verification methods returned by Roblox for this account.
    pub available_methods: Vec<ChallengeMethodOption>,
}

impl From<&PendingChallengeEntry> for PendingChallengeDto {
    fn from(entry: &PendingChallengeEntry) -> Self {
        Self {
            pending_id: entry.pending_id,
            account_id: entry.account_id,
            username: entry.username.clone(),
            display_name: entry.display_name.clone(),
            tool_id: entry.tool_id.clone(),
            reason: entry.signal.reason.clone(),
            action_type: entry.signal.action_type.clone(),
            fallback_url: entry.fallback_url.clone(),
            available_methods: entry.available_methods.clone(),
        }
    }
}

/// Replay result returned to the frontend after submitting a 2FA verification code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeReplayResultDto {
    /// Target account UUID whose tool was replayed.
    pub account_id: Uuid,
    /// Target account username.
    pub username: String,
    /// Canonical tool identifier.
    pub tool_id: String,
    /// Updated tool execution outcome after challenge continuation.
    pub outcome: ToolOutcome,
}

/// Lists all pending interactive 2FA/challenge prompts currently queued in FIFO order.
#[tauri::command]
pub async fn challenge_list_pending(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<PendingChallengeDto>>, ()> {
    let queue = state.pending_challenges.read().await;
    let list: Vec<PendingChallengeDto> = queue.iter().map(PendingChallengeDto::from).collect();
    Ok(SamCommandResponse::success(list))
}

/// Sends or resends a verification code / trusted-device prompt for `pending_id`.
#[tauri::command]
pub async fn challenge_send_code(
    state: State<'_, SamAppState>,
    pending_id: Uuid,
    media_type: TwoStepMediaType,
) -> Result<SamCommandResponse<String>, ()> {
    let entry = {
        let queue = state.pending_challenges.read().await;
        queue.iter().find(|e| e.pending_id == pending_id).cloned()
    };
    let Some(entry) = entry else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Verification prompt expired or was already completed",
        )));
    };
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let rec = match store.get(entry.account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let ep = {
        let cfg = state.config.read().await;
        ToolEndpoints::from_config(&cfg)
    };
    let svc = InteractiveChallengeService::new(&ep.twostep, &ep.apis);
    let res = svc
        .send_challenge_code(&state.pipeline, &rec, &entry.signal, media_type)
        .await;
    Ok(SamCommandResponse::from_result(res))
}

/// Verifies `code`, completes `/challenge/v1/continue`, and automatically replays the original tool.
#[tauri::command]
pub async fn challenge_submit_and_replay(
    app: AppHandle,
    state: State<'_, SamAppState>,
    pending_id: Uuid,
    media_type: TwoStepMediaType,
    code: String,
) -> Result<SamCommandResponse<ChallengeReplayResultDto>, ()> {
    let entry = {
        let queue = state.pending_challenges.read().await;
        queue.iter().find(|e| e.pending_id == pending_id).cloned()
    };
    let Some(entry) = entry else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Verification prompt expired or was already completed",
        )));
    };
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let mut rec = match store.get(entry.account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let ep = {
        let cfg = state.config.read().await;
        ToolEndpoints::from_config(&cfg)
    };
    let svc = InteractiveChallengeService::new(&ep.twostep, &ep.apis);
    let replay_headers = match svc
        .verify_and_continue(&state.pipeline, &rec, &entry.signal, media_type, &code)
        .await
    {
        Ok(h) => h,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    // Remove the satisfied challenge from queue and stage replay headers for the immediate re-run.
    {
        let mut queue = state.pending_challenges.write().await;
        queue.retain(|e| e.pending_id != pending_id);
    }
    state.pipeline.stage_replay_headers(rec.account_id, replay_headers);

    let ov = extract_override_token(&entry.tool_params);
    let outcome = execute_tool_for_account(
        &entry.tool_id,
        &state.pipeline,
        &store,
        Some(state.audit_logger.as_ref()),
        &ep,
        &mut rec,
        &entry.tool_params,
        ov,
    )
    .await;

    state
        .record_audit(
            AuditLevel::Info,
            "challenge",
            &format!(
                "Verified {:?} challenge for @{} and replayed tool '{}'",
                media_type, entry.username, entry.tool_id
            ),
        )
        .await;
    let _ = app.emit("sam://vault-updated", ());
    trigger_sync_signal(app.clone(), &state, "challenge_replayed");

    Ok(SamCommandResponse::success(ChallengeReplayResultDto {
        account_id: entry.account_id,
        username: entry.username,
        tool_id: entry.tool_id,
        outcome,
    }))
}

/// Removes a pending challenge entry from the queue when the user skips an account.
#[tauri::command]
pub async fn challenge_dismiss(
    state: State<'_, SamAppState>,
    pending_id: Uuid,
) -> Result<SamCommandResponse<bool>, ()> {
    let mut queue = state.pending_challenges.write().await;
    let before = queue.len();
    queue.retain(|e| e.pending_id != pending_id);
    Ok(SamCommandResponse::success(queue.len() < before))
}

/// Checks whether `pipeline` recorded an interactive challenge for `rec` during the just-executed
/// tool and queues a [`PendingChallengeEntry`] with account-specific Roblox verification methods.
#[allow(clippy::too_many_arguments)]
pub async fn capture_pending_challenge_if_any(
    tool_id: &str,
    pipeline: &std::sync::Arc<sam_core::roblox_api::pipeline::RobloxHttpPipeline<sam_core::region::VietnamLoginGuard>>,
    ep: &ToolEndpoints,
    rec: &sam_core::account::AccountRecord,
    params: &Value,
    pending_queue: &std::sync::Arc<tokio::sync::RwLock<Vec<PendingChallengeEntry>>>,
    outcome: ToolOutcome,
) -> ToolOutcome {
    let Some(signal) = pipeline.take_last_interactive_challenge(Some(rec.account_id)) else {
        return outcome;
    };
    let svc = InteractiveChallengeService::new(&ep.twostep, &ep.apis);
    let methods = svc.fetch_available_methods(pipeline, rec, &signal).await;
    let fallback_url = match &outcome {
        ToolOutcome::InteractiveChallengeRequired { fallback_url, .. } => fallback_url.clone(),
        _ => None,
    };
    let display_name = rec
        .display_name
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| rec.username.clone());
    let reason = signal.reason.clone();
    pending_queue.write().await.push(PendingChallengeEntry {
        pending_id: Uuid::new_v4(),
        account_id: rec.account_id,
        username: rec.username.clone(),
        display_name,
        tool_id: tool_id.to_owned(),
        tool_params: params.clone(),
        signal,
        fallback_url: fallback_url.clone(),
        available_methods: methods,
    });
    ToolOutcome::InteractiveChallengeRequired {
        reason,
        fallback_url,
    }
}
