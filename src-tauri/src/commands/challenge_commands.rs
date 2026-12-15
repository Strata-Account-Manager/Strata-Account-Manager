//! Typed Tauri commands for the global interactive 2FA / Challenge Queue & Live Session Replay.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Enforce 30s hard timeouts on challenge send/verify/refresh/replay to eliminate infinite modal hangs, and scope staged 2FA replay headers to the challenged (method, url).
//! - 1.0.3 (2026-12-15): Extract DTO structs into challenge_dto.rs to stay cleanly under 300 lines.
//! - 1.0.2 (2026-12-15): Pin LiveChallengeSession inside PendingChallengeEntry across send_code, verify_and_continue, and tool replay; keep session open on code retry; queue chained 2nd challenges; expose challenge_refresh and live connection metadata.
//! - 1.0.1 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.

pub use crate::commands::challenge_dto::{
    ChallengeReplayResultDto, PendingChallengeDto, PendingChallengeEntry,
};
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::tool_executor::{ToolEndpoints, execute_tool_for_account, extract_override_token};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::roblox_api::pipeline::{InteractiveChallengeService, TwoStepMediaType};
use sam_core::storage::VaultRepository;
use sam_core::tools::ToolOutcome;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

const CHALLENGE_OP_TIMEOUT: Duration = Duration::from_secs(30);

async fn lookup_pending(state: &SamAppState, pending_id: Uuid) -> Result<PendingChallengeEntry, SamError> {
    let queue = state.pending_challenges.read().await;
    queue
        .iter()
        .find(|e| e.pending_id == pending_id)
        .cloned()
        .ok_or_else(|| SamError::invalid_input("Verification prompt expired or was already completed"))
}

/// Lists all pending interactive 2FA/challenge prompts currently queued in FIFO order.
#[tauri::command]
pub async fn challenge_list_pending(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<PendingChallengeDto>>, ()> {
    let queue = state.pending_challenges.read().await;
    Ok(SamCommandResponse::success(queue.iter().map(PendingChallengeDto::from).collect()))
}

/// Sends or resends a verification code / trusted-device prompt over the pinned live session.
#[tauri::command]
pub async fn challenge_send_code(
    state: State<'_, SamAppState>,
    pending_id: Uuid,
    media_type: TwoStepMediaType,
) -> Result<SamCommandResponse<String>, ()> {
    let entry = match lookup_pending(&state, pending_id).await {
        Ok(e) => e,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let rec = match store.get(entry.account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let ep = { let cfg = state.config.read().await; ToolEndpoints::from_config(&cfg) };
    let svc = InteractiveChallengeService::new(&ep.twostep, &ep.apis);
    let res = match tokio::time::timeout(
        CHALLENGE_OP_TIMEOUT,
        svc.send_challenge_code_on_session(
            &state.pipeline,
            entry.live_session.as_deref(),
            &rec,
            &entry.signal,
            media_type,
        ),
    )
    .await
    {
        Ok(inner) => inner,
        Err(_) => Err(SamError::network(
            "Timed out waiting for Roblox to send the verification code (30s). Check VPN/proxy and retry.",
        )),
    };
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
    let entry = match lookup_pending(&state, pending_id).await {
        Ok(e) => e,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let mut rec = match store.get(entry.account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let ep = { let cfg = state.config.read().await; ToolEndpoints::from_config(&cfg) };
    if let Some(live) = &entry.live_session {
        state.pipeline.stage_challenge_session(rec.account_id, Arc::clone(live));
    }
    let ov = extract_override_token(&entry.tool_params);
    if tokio::time::timeout(
        CHALLENGE_OP_TIMEOUT,
        execute_tool_for_account(
            &entry.tool_id, &state.pipeline, &store, Some(state.audit_logger.as_ref()), &ep, &mut rec, &entry.tool_params, ov,
        ),
    )
    .await
    .is_err()
    {
        return Ok(SamCommandResponse::failure(SamError::network(
            "Timed out refreshing the Roblox 2FA challenge (30s). Check your VPN/proxy and try again.",
        )));
    }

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
        None => Ok(SamCommandResponse::failure(SamError::invalid_input("Verification prompt was closed before refresh finished"))),
    }
}

/// Verifies `code` over the pinned live Roblox session, completes `/challenge/v1/continue`, and
/// replays the original tool over that exact same keep-alive connection.
#[tauri::command]
pub async fn challenge_submit_and_replay(
    app: AppHandle,
    state: State<'_, SamAppState>,
    pending_id: Uuid,
    media_type: TwoStepMediaType,
    code: String,
) -> Result<SamCommandResponse<ChallengeReplayResultDto>, ()> {
    let entry = match lookup_pending(&state, pending_id).await {
        Ok(e) => e,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let mut rec = match store.get(entry.account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let ep = { let cfg = state.config.read().await; ToolEndpoints::from_config(&cfg) };
    let svc = InteractiveChallengeService::new(&ep.twostep, &ep.apis);
    let replay_headers = match tokio::time::timeout(
        CHALLENGE_OP_TIMEOUT,
        svc.verify_and_continue_on_session(
            &state.pipeline,
            entry.live_session.as_deref(),
            &rec,
            &entry.signal,
            media_type,
            &code,
        ),
    )
    .await
    {
        Ok(Ok(h)) => h,
        Ok(Err(err)) => return Ok(SamCommandResponse::failure(err)),
        Err(_) => {
            return Ok(SamCommandResponse::failure(SamError::network(
                "Timed out verifying 2FA code with Roblox (30s). Click Refresh Challenge or try again.",
            )));
        }
    };

    let target_method = entry.live_session.as_ref().and_then(|s| s.target_method.clone());
    let target_url = entry.live_session.as_ref().and_then(|s| s.target_url.clone());
    state.pipeline.stage_replay_headers_for(rec.account_id, replay_headers, target_method, target_url);
    if let Some(live) = &entry.live_session {
        state.pipeline.stage_challenge_session(rec.account_id, Arc::clone(live));
    }

    let ov = extract_override_token(&entry.tool_params);
    let raw_outcome = match tokio::time::timeout(
        CHALLENGE_OP_TIMEOUT,
        execute_tool_for_account(
            &entry.tool_id, &state.pipeline, &store, Some(state.audit_logger.as_ref()), &ep, &mut rec, &entry.tool_params, ov,
        ),
    )
    .await
    {
        Ok(out) => out,
        Err(_) => ToolOutcome::Failed {
            reason: "2FA code verified, but replaying the Roblox action timed out after 30s. Check your connection and verify whether the change applied.".to_owned(),
        },
    };

    {
        let mut queue = state.pending_challenges.write().await;
        queue.retain(|e| e.pending_id != pending_id);
    }
    let outcome = capture_pending_challenge_if_any(
        &entry.tool_id, &state.pipeline, &ep, &rec, &entry.tool_params, &state.pending_challenges, raw_outcome,
    ).await;
    if matches!(outcome, ToolOutcome::InteractiveChallengeRequired { .. }) {
        let _ = app.emit("sam://challenge-queue-updated", ());
    }

    state.record_audit(
        AuditLevel::Info,
        "challenge",
        &format!("Verified {:?} challenge for @{} and replayed tool '{}'", media_type, entry.username, entry.tool_id),
    ).await;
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

/// Captures an interactive challenge + its pinned live session for `rec` and queues it.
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
    let methods = svc.fetch_available_methods_on_session(pipeline, live_session.as_deref(), rec, &signal).await;
    let fallback_url = match &outcome {
        ToolOutcome::InteractiveChallengeRequired { fallback_url, .. } => fallback_url.clone(),
        _ => None,
    };
    let display_name = rec.display_name.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| rec.username.clone());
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
    ToolOutcome::InteractiveChallengeRequired { reason, fallback_url }
}
