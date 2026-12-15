//! Batch account tool execution Tauri commands with real-time progress events and cancellation.
//!
//! @version 1.0.8
//! Changelog:
//! - 1.0.8 (2026-12-15): Force sequential execution (concurrency = 1) for change_password batches so interactive 2FA challenges resolve cleanly per account without colliding.
//! - 1.0.7 (2026-12-15): Continue batch progress emitter on broadcast RecvError::Lagged and trigger instant multi-device sync after batch tool updates.
//! - 1.0.6 (2026-12-14): Emit sam://vault-updated when batch tool execution finishes so live account status dots refresh automatically.
//! - 1.0.5 (2026-12-14): Queue per-account interactive 2FA challenges during batch execution via capture_pending_challenge_if_any.
//! - 1.0.4 (2026-12-14): Enforce single-account tool capacity guard on backend and pass per-account 1-based `_batch_index` for dynamic display name templates.
//! - 1.0.3 (2026-12-14): Fix swapped (auth_url, users_url) order in CheckLiveTool, wire CheckRobuxTool users_url, and add generic tools_run_batch_generic supporting all 24 tools.
//! - 1.0.2 (2026-12-13): Align CheckLiveTool::execute arguments with sam-core.
//! - 1.0.1 (2026-12-13): Align BatchToolRunner::run and broadcast subscribe() event streaming with sam-core.

use crate::commands::challenge_commands::capture_pending_challenge_if_any;
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::tool_executor::{ToolEndpoints, execute_tool_for_account, extract_override_token};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::region::ContinueAnywayOnceToken;
use sam_core::storage::VaultRepository;
use sam_core::tools::{BatchExecutionReport, BatchToolRunner};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

async fn dispatch_batch(
    app: AppHandle,
    state: &SamAppState,
    tool_id: String,
    account_ids: Vec<Uuid>,
    params: Value,
    concurrency: Option<usize>,
    vn_override: Option<ContinueAnywayOnceToken>,
) -> Result<SamCommandResponse<BatchExecutionReport>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let all = match store.list().await {
        Ok(v) => v,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let targets: Vec<_> = all
        .into_iter()
        .filter(|a| account_ids.is_empty() || account_ids.contains(&a.account_id))
        .collect();

    if targets.len() > 1
        && state
            .tool_registry
            .get(&tool_id)
            .is_some_and(|meta| !meta.supports_batch)
    {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "This tool only supports 1 account at a time. Select a single account and run again.",
        )));
    }

    let cancel = CancellationToken::new();
    *state.active_batch_cancel.write().await = Some(cancel.clone());

    let ep = Arc::new({
        let cfg = state.config.read().await;
        ToolEndpoints::from_config(&cfg)
    });
    let effective_concurrency = if tool_id == "change_password" {
        1
    } else {
        concurrency.unwrap_or(6)
    };
    let runner = BatchToolRunner::new(effective_concurrency);
    let mut rx = runner.subscribe();
    let app_clone = app.clone();
    let emitter = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let _ = app_clone.emit("sam://batch-progress", &ev);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let pipeline = Arc::clone(&state.pipeline);
    let audit = Arc::clone(&state.audit_logger);
    let pending_q = Arc::clone(&state.pending_challenges);
    let params_arc = Arc::new(params);
    let seq_counter = Arc::new(AtomicUsize::new(1));
    let tid = tool_id.clone();

    let report = runner
        .run(tool_id, targets, cancel, move |mut acc, _tok| {
            let pipe = Arc::clone(&pipeline);
            let store_c = Arc::clone(&store);
            let audit_c = Arc::clone(&audit);
            let pending_c = Arc::clone(&pending_q);
            let ep_c = Arc::clone(&ep);
            let mut per_params = (*params_arc).clone();
            let batch_idx = seq_counter.fetch_add(1, Ordering::Relaxed);
            if let Some(obj) = per_params.as_object_mut() {
                obj.insert("_batch_index".to_owned(), json!(batch_idx));
            }
            let tid_c = tid.clone();
            let ov = vn_override.clone();
            async move {
                let outcome = execute_tool_for_account(
                    &tid_c,
                    &pipe,
                    &store_c,
                    Some(audit_c.as_ref()),
                    &ep_c,
                    &mut acc,
                    &per_params,
                    ov,
                )
                .await;
                capture_pending_challenge_if_any(
                    &tid_c,
                    &pipe,
                    &ep_c,
                    &acc,
                    &per_params,
                    &pending_c,
                    outcome,
                )
                .await
            }
        })
        .await;

    emitter.abort();
    *state.active_batch_cancel.write().await = None;
    let _ = app.emit("sam://vault-updated", ());
    if report.total > 0 {
        trigger_sync_signal(app, state, "batch_tools");
    }
    Ok(SamCommandResponse::success(report))
}

/// Runs `CheckLiveTool` in batch across selected accounts, streaming `sam://batch-progress` events.
#[tauri::command]
pub async fn tools_run_check_live_batch(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_ids: Vec<Uuid>,
    concurrency: Option<usize>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<BatchExecutionReport>, ()> {
    let ov = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });
    dispatch_batch(app, &state, "check_live".to_owned(), account_ids, json!({}), concurrency, ov).await
}

/// Runs `CheckRobuxTool` in batch across selected accounts, streaming `sam://batch-progress` events.
#[tauri::command]
pub async fn tools_run_check_robux_batch(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_ids: Vec<Uuid>,
    concurrency: Option<usize>,
) -> Result<SamCommandResponse<BatchExecutionReport>, ()> {
    dispatch_batch(app, &state, "check_robux".to_owned(), account_ids, json!({}), concurrency, None).await
}

/// Runs any of the 24 built-in tools across `account_ids` with live `sam://batch-progress` streaming.
#[tauri::command]
pub async fn tools_run_batch_generic(
    app: AppHandle,
    state: State<'_, SamAppState>,
    tool_id: String,
    account_ids: Vec<Uuid>,
    params: Value,
    concurrency: Option<usize>,
) -> Result<SamCommandResponse<BatchExecutionReport>, ()> {
    let ov = extract_override_token(&params);
    dispatch_batch(app, &state, tool_id, account_ids, params, concurrency, ov).await
}

/// Immediately cancels the active batch tool execution if one is running.
#[tauri::command]
pub async fn tools_cancel_active_batch(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<bool>, ()> {
    if let Some(cancel) = state.active_batch_cancel.read().await.as_ref() {
        cancel.cancel();
        return Ok(SamCommandResponse::success(true));
    }
    Ok(SamCommandResponse::success(false))
}
