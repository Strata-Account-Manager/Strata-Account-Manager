//! Typed Tauri commands for the 24 built-in account tools and password-only warning popup enforcement.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-14): Enforce enforce_authenticated_live_account on Copy Password, Copy Credentials, Copy Username, and Formatted Export commands.
//! - 1.0.2 (2026-12-13): Align ToolRegistry::list_all, SensitiveClipboardExport::value, ToolWarningPopup error type, and FormattedTextExportTool::export.
//! - 1.0.1 (2026-12-13): Extract batch execution commands to tools_batch_commands.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::storage::VaultRepository;
use sam_core::tools::{
    CopyCredentialsTool, CopyPasswordTool, CopyUsernameTool, FormattedTextExportTool,
    TextExportFormat, ToolMetadata, ToolWarningPopup, enforce_authenticated_live_account,
};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

/// Result of a clipboard or single-account credential tool invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClipboardToolResultDto {
    /// Value ready to copy to OS clipboard (only returned on explicit user copy action).
    Copied {
        /// Plaintext value destined for OS clipboard.
        clipboard_text: String,
        /// Safe English status summary.
        summary: String,
    },
    /// Credential guard blocked execution and emitted a `WARN` audit entry; UI MUST display popup.
    WarningPopup {
        /// Structured English warning popup payload.
        popup: ToolWarningPopup,
    },
}

/// Lists metadata for all 24 built-in account tools from `ToolRegistry`.
#[tauri::command]
pub async fn tools_list_catalog(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<ToolMetadata>>, ()> {
    let items: Vec<ToolMetadata> = state
        .tool_registry
        .list_all()
        .into_iter()
        .cloned()
        .collect();
    Ok(SamCommandResponse::success(items))
}

/// Runs `CopyPasswordTool` on `account_id`. Non-`UserPass` accounts emit `AuditLevel::Warn` + Popup!
#[tauri::command]
pub async fn tools_run_copy_password(
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<ClipboardToolResultDto>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(
                "Account not found",
            )));
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    if let Err(popup) = enforce_authenticated_live_account(
        "copy_password",
        "Copy Password",
        &rec,
        Some(state.audit_logger.as_ref()),
    ) {
        return Ok(SamCommandResponse::success(ClipboardToolResultDto::WarningPopup { popup }));
    }
    match CopyPasswordTool::execute(&rec, Some(state.audit_logger.as_ref())) {
        Ok(export) => Ok(SamCommandResponse::success(ClipboardToolResultDto::Copied {
            clipboard_text: export.value.expose_secret().to_owned(),
            summary: export.summary,
        })),
        Err(popup) => Ok(SamCommandResponse::success(
            ClipboardToolResultDto::WarningPopup { popup },
        )),
    }
}

/// Runs `CopyCredentialsTool` (`username:password`) with mandatory `WARN + Popup` guard.
#[tauri::command]
pub async fn tools_run_copy_credentials(
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<ClipboardToolResultDto>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(
                "Account not found",
            )));
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    if let Err(popup) = enforce_authenticated_live_account(
        "copy_credentials",
        "Copy Credentials",
        &rec,
        Some(state.audit_logger.as_ref()),
    ) {
        return Ok(SamCommandResponse::success(ClipboardToolResultDto::WarningPopup { popup }));
    }
    match CopyCredentialsTool::execute(&rec, Some(state.audit_logger.as_ref())) {
        Ok(export) => Ok(SamCommandResponse::success(ClipboardToolResultDto::Copied {
            clipboard_text: export.value.expose_secret().to_owned(),
            summary: export.summary,
        })),
        Err(popup) => Ok(SamCommandResponse::success(
            ClipboardToolResultDto::WarningPopup { popup },
        )),
    }
}

/// Copies the account username safely.
#[tauri::command]
pub async fn tools_run_copy_username(
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<ClipboardToolResultDto>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(
                "Account not found",
            )));
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Err(popup) = enforce_authenticated_live_account(
        "copy_username",
        "Copy Username",
        &rec,
        Some(state.audit_logger.as_ref()),
    ) {
        return Ok(SamCommandResponse::success(ClipboardToolResultDto::WarningPopup { popup }));
    }
    match CopyUsernameTool::execute(&rec) {
        Ok(username) => Ok(SamCommandResponse::success(ClipboardToolResultDto::Copied {
            clipboard_text: username.clone(),
            summary: format!("Copied username @{username}"),
        })),
        Err(popup) => Ok(SamCommandResponse::success(
            ClipboardToolResultDto::WarningPopup { popup },
        )),
    }
}

/// Exports selected accounts in the chosen text format (`FiveLineReport`, `Csv`, `Json`).
#[tauri::command]
pub async fn tools_run_export_text(
    state: State<'_, SamAppState>,
    account_ids: Vec<Uuid>,
    format: TextExportFormat,
    include_passwords: Option<bool>,
    include_cookies: Option<bool>,
) -> Result<SamCommandResponse<serde_json::Value>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let all = match store.list().await {
        Ok(v) => v,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let selected: Vec<_> = all
        .into_iter()
        .filter(|a| (account_ids.is_empty() || account_ids.contains(&a.account_id)) && a.is_authenticated_live())
        .collect();
    if selected.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "No authenticated accounts with valid cookies are selected for export",
        )));
    }

    let output = FormattedTextExportTool::export(
        &selected,
        format,
        include_passwords.unwrap_or(false),
        include_cookies.unwrap_or(false),
        Some(state.audit_logger.as_ref()),
    );

    Ok(SamCommandResponse::success(serde_json::json!({
        "exported_count": selected.len(),
        "text": output.payload.expose_secret(),
        "warning_popups": output.warnings,
    })))
}
