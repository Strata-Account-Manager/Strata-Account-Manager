//! Typed Tauri commands for the 25 built-in account tools and multi-account credential copy with warning popups.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-14): Add tools_run_copy_batch supporting multi-account copy_password, copy_credentials (user:pass[:totp]), copy_full_credentials (user:pass:totp:cookie), and copy_username (1 account per line).
//! - 1.0.3 (2026-12-14): Enforce enforce_authenticated_live_account on Copy Password, Copy Credentials, Copy Username, and Formatted Export commands.
//! - 1.0.2 (2026-12-13): Align ToolRegistry::list_all, SensitiveClipboardExport::value, ToolWarningPopup error type, and FormattedTextExportTool::export.
//! - 1.0.1 (2026-12-13): Extract batch execution commands to tools_batch_commands.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::storage::VaultRepository;
use sam_core::tools::{
    CopyCredentialsTool, CopyFullCredentialsTool, CopyPasswordTool, CopyUsernameTool,
    FormattedTextExportTool, TextExportFormat, ToolMetadata, ToolWarningPopup,
    enforce_authenticated_live_account,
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

/// Multi-account copy result joining valid accounts 1-per-line alongside any warning popups.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchCopyResultDto {
    /// Joined multi-line clipboard text (1 account per line).
    pub clipboard_text: String,
    /// Number of accounts included in `clipboard_text`.
    pub copied_count: usize,
    /// Warning popups for accounts skipped due to login source or missing live cookie.
    pub warnings: Vec<ToolWarningPopup>,
    /// Safe English confirmation summary.
    pub summary: String,
}

/// Copies credentials, passwords, full credentials (`user:pass:totp:cookie`), or usernames across
/// multiple accounts (1 line per account), returning structured `WARN + Popup` alerts for skipped accounts.
#[tauri::command]
pub async fn tools_run_copy_batch(
    state: State<'_, SamAppState>,
    tool_id: String,
    account_ids: Vec<Uuid>,
) -> Result<SamCommandResponse<BatchCopyResultDto>, ()> {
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
    if targets.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Select at least one account first",
        )));
    }

    let audit = Some(state.audit_logger.as_ref());
    let mut lines: Vec<String> = Vec::new();
    let mut warnings: Vec<ToolWarningPopup> = Vec::new();

    for rec in &targets {
        if let Err(popup) = enforce_authenticated_live_account(tool_id.trim(), tool_id.trim(), rec, audit) {
            warnings.push(popup);
            continue;
        }
        let item = match tool_id.trim() {
            "copy_password" => CopyPasswordTool::execute(rec, audit).map(|e| e.value.expose_secret().to_owned()),
            "copy_credentials" => CopyCredentialsTool::execute(rec, audit).map(|e| e.value.expose_secret().to_owned()),
            "copy_full_credentials" => CopyFullCredentialsTool::execute(rec, audit).map(|e| e.value.expose_secret().to_owned()),
            "copy_username" => CopyUsernameTool::execute(rec),
            other => {
                return Ok(SamCommandResponse::failure(SamError::invalid_input(format!(
                    "Unsupported batch copy tool '{other}'"
                ))));
            }
        };
        match item {
            Ok(line) => lines.push(line),
            Err(popup) => warnings.push(popup),
        }
    }

    let copied_count = lines.len();
    let summary = if warnings.is_empty() {
        format!("Copied {copied_count} account(s) (1 per line)")
    } else {
        format!("Copied {copied_count} account(s); skipped {} account(s)", warnings.len())
    };
    Ok(SamCommandResponse::success(BatchCopyResultDto {
        clipboard_text: lines.join("\n"),
        copied_count,
        warnings,
        summary,
    }))
}
