//! Typed Tauri commands for the global interactive 2FA / Challenge Queue & Live Session Replay.
//!
//! Keeps a dedicated live HTTP session (`LiveChallengeSession`: keep-alive connection pool,
//! accumulated Roblox session/WAF cookies, and resolved proxy transport) pinned to each open
//! challenge prompt until verification succeeds or the user dismisses the modal.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Pin LiveChallengeSession inside PendingChallengeEntry across send_code, verify_and_continue, and tool replay; keep session open on code retry; queue chained 2nd challenges; expose challenge_refresh and live connection metadata.
//! - 1.0.1 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.
//! - 1.0.0 (2026-12-14): Initial challenge_commands exposing list, send_code, submit_and_replay, and dismiss.

use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::tool_executor::{ToolEndpoints, execute_tool_for_account, extract_override_token};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::roblox_api::pipeline::{
    ChallengeKind, ChallengeMethodOption, InteractiveChallengeService, InteractiveChallengeSignal,
    LiveChallengeSession, TwoStepMediaType,
};
use sam_core::storage::VaultRepository;
use sam_core::tools::ToolOutcome;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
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
    /// Live keep-alive Roblox HTTP session + 403 cookie jar kept open until verified or dismissed.
    pub live_session: Option<Arc<LiveChallengeSession>>,
    /// Optional fallback Roblox web URL (for browser-only ProofOfWork/CAPTCHA/Passkey/SecurityKey).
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
    /// Classified Roblox challenge kind (`two_step_verification`, `proof_of_work`, `captcha`, etc.).
    pub challenge_kind: ChallengeKind,
    /// Roblox `actionType` (e.g., `PasswordChange`, `Generic`).
    pub action_type: String,
    /// True while a live keep-alive HTTP session to Roblox is pinned for this modal.
    pub live_session_connected: bool,
    /// Transport label for the pinned session (`"Direct"` or `"Proxy (...)"`).
    pub live_transport_label: String,
    /// Optional fallback URL for browser-based verification.
    pub fallback_url: Option<String>,
    /// Enabled verification methods returned by Roblox for this account.
    pub available_methods: Vec<ChallengeMethodOption>,
}

impl From<&PendingChallengeEntry> for PendingChallengeDto {
    fn from(entry: &PendingChallengeEntry) -> Self {
        let (live_session_connected, live_transport_label) = match &entry.live_session {
            Some(sess) => (true, sess.transport_label.clone()),
            None => (false, "Direct".to_owned()),
        };
        Self {
            pending_id: entry.pending_id,
            account_id: entry.account_id,
            username: entry.username.clone(),
            display_name: entry.display_name.clone(),
            tool_id: entry.tool_id.clone(),
            reason: entry.signal.reason.clone(),
            challenge_kind: entry.signal.kind.clone(),
            action_type: entry.signal.action_type.clone(),
            live_session_connected,
            live_transport_label,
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

/// Sends or resends a verification code / trusted-device prompt over the pinned live session.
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
        .send_challenge_code_on_session(
            &state.pipeline,
            entry.live_session.as_deref(),
            &rec,
            &entry.signal,
            media_type,
        )
        .await;
    Ok(SamCommandResponse::from_result(res))
}

/// Re-triggers the original tool to obtain a fresh Roblox `challengeId` and pinned live session
/// if the active challenge expired while the verification modal was open.
#[tauri::command]
pub async fn challenge_refresh(
    app: AppHandle,
    state: State<'_, SamAppState>,
    pending_id: Uuid,
) -> Result<SamCommandResponse<PendingChallengeDto>, ()> {
    let entry = {
        let queue = state.pending_challenges.read().await;
        queue.iter().find(|e| e.pending_id == pending_id).cloned()
    };
    let Some(entry) = entry else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Verification prompt is no longer active",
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
    if let Some(live) = &entry.live_session {
        state
            .pipeline
            .stage_challenge_session(rec.account_id, Arc::clone(live));
    }
    let ov = extract_override_token(&entry.tool_params);
    let _ = execute_tool_for_account(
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

    let Some(fresh_signal) = state.pipeline.take_last_interactive_challenge(Some(rec.account_id)) else {
        return Ok(SamCommandResponse::failure(SamError::roblox_api(
            "Roblox did not issue a fresh challenge; close this prompt and run the tool again.",
        )));
    };
    let fresh_session = state
        .pipeline
        .take_last_challenge_session(Some(rec.account_id))
        .or(entry.live_session.clone());
    let svc = InteractiveChallengeService::new(&ep.twostep, &ep.apis);
    let fresh_methods = svc
        .fetch_available_methods_on_session(&state.pipeline, fresh_session.as_deref(), &rec, &fresh_signal)
        .await;

    let mut updated_dto = None;
    {
        let mut queue = state.pending_challenges.write().await;
        if let Some(slot) = queue.iter_mut().find(|e| e.pending_id == pending_id) {
            slot.signal = fresh_signal;
            slot.live_session = fresh_session;
            slot.available_methods = fresh_methods;
            updated_dto = Some(PendingChallengeDto::from(&*slot));
        }
    }
    let _ = app.emit("sam://challenge-queue-updated", ());
    match updated_dto {
        Some(dto) => Ok(SamCommandResponse::success(dto)),
        None => Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Verification prompt was closed before refresh finished",
        ))),
    }
}

/// Verifies `code` over the pinned live Roblox session, completes `/challenge/v1/continue`, and
/// replays the original tool over that exact same keep-alive connection. Keeps the live session
/// open if Roblox rejects the code so the user can retry immediately without losing context.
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
        .verify_and_continue_on_session(
            &state.pipeline,
            entry.live_session.as_deref(),
            &rec,
            &entry.signal,
            media_type,
            &code,
        )
        .await
    {
        Ok(h) => h,
        // Keep entry + pinned live_session alive so the user can enter the next 6-digit code cleanly!
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    // Stage BOTH replay headers and the live keep-alive session for the immediate tool replay.
    state.pipeline.stage_replay_headers(rec.account_id, replay_headers);
    if let Some(live) = &entry.live_session {
        state
            .pipeline
            .stage_challenge_session(rec.account_id, Arc::clone(live));
    }

    let ov = extract_override_token(&entry.tool_params);
    let raw_outcome = execute_tool_for_account(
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

    // Remove the completed challenge (releasing its live session) and queue any chained 2nd challenge.
    {
        let mut queue = state.pending_challenges.write().await;
        queue.retain(|e| e.pending_id != pending_id);
    }
    let outcome = capture_pending_challenge_if_any(
        &entry.tool_id,
        &state.pipeline,
        &ep,
        &rec,
        &entry.tool_params,
        &state.pending_challenges,
        raw_outcome,
    )
    .await;
    if matches!(outcome, ToolOutcome::InteractiveChallengeRequired { .. }) {
        let _ = app.emit("sam://challenge-queue-updated", ());
    }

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

/// Removes a pending challenge entry from the queue and drops its pinned live Roblox session.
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

/// Captures an interactive challenge + its pinned [`LiveChallengeSession`] for `rec` and queues it.
#[allow(clippy::too_many_arguments)]
pub async fn capture_pending_challenge_if_any(
    tool_id: &str,
    pipeline: &Arc<sam_core::roblox_api::pipeline::RobloxHttpPipeline<sam_core::region::VietnamLoginGuard>>,
    ep: &ToolEndpoints,
    rec: &sam_core::account::AccountRecord,
    params: &Value,
    pending_queue: &Arc<tokio::sync::RwLock<Vec<PendingChallengeEntry>>>,
    outcome: ToolOutcome,
) -> ToolOutcome {
    let Some(signal) = pipeline.take_last_interactive_challenge(Some(rec.account_id)) else {
        return outcome;
    };
    let live_session = pipeline.take_last_challenge_session(Some(rec.account_id));
    let svc = InteractiveChallengeService::new(&ep.twostep, &ep.apis);
    let methods = svc
        .fetch_available_methods_on_session(pipeline, live_session.as_deref(), rec, &signal)
        .await;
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
        live_session,
        fallback_url: fallback_url.clone(),
        available_methods: methods,
    });
    ToolOutcome::InteractiveChallengeRequired {
        reason,
        fallback_url,
    }
}
