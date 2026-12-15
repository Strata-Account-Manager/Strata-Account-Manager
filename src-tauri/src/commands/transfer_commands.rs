//! Typed Tauri IPC commands for 6-format portable account export & import with native OS Save/Open dialogs.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Add vault_import_accounts_bytes (32 MiB cap) so iOS and Android can import all 6 portable formats via native mobile file pickers.
//! - 1.0.3 (2026-12-14): Trigger instant multi-device sync signal after account export and import.
//! - 1.0.2 (2026-12-14): Add mobile fallback cfg branch in system_open_exports_folder so Android/iOS targets compile cleanly.
//! - 1.0.1 (2026-12-14): Add native OS Save As (`vault_export_accounts_with_dialog`) and Open File (`vault_import_accounts_with_dialog`) commands via `rfd` so users can choose any path.
//! - 1.0.0 (2026-12-14): Initial transfer_commands wiring AccountTransferCodec to atomic SAMData/Exports persistence and vault upsert.

use crate::commands::sync_runtime::trigger_sync_signal;
use crate::state::{SamAppState, SamCommandResponse};
use chrono::Utc;
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::importers::{AccountTransferCodec, AccountTransferFormat};
use sam_core::storage::VaultRepository;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

/// Metadata returned after exporting vault accounts to disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportTransferResultDto {
    /// Absolute path of the exported file.
    pub file_path: String,
    /// Filename including canonical extension.
    pub file_name: String,
    /// Number of accounts exported.
    pub account_count: usize,
    /// Output file size in bytes.
    pub size_bytes: usize,
}

/// Summary returned after importing accounts from a portable file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportTransferResultDto {
    /// Number of accounts saved into the encrypted vault.
    pub imported_count: usize,
    /// Normalized format extension imported.
    pub format: String,
    /// Source filename imported.
    pub file_name: String,
}

fn dialog_filter_for(fmt: AccountTransferFormat) -> (&'static str, &'static [&'static str]) {
    match fmt {
        AccountTransferFormat::Tsv => ("TSV Spreadsheet (*.tsv)", &["tsv"]),
        AccountTransferFormat::Docx => ("Word Document (*.docx)", &["docx"]),
        AccountTransferFormat::Json => ("JSON Archive (*.json)", &["json"]),
        AccountTransferFormat::Zip => ("ZIP Archive (*.zip)", &["zip"]),
        AccountTransferFormat::TarGz => ("GZIP TAR Archive (*.tar.gz, *.tgz)", &["gz", "tgz"]),
        AccountTransferFormat::Zstd => ("Zstandard Archive (*.zstd, *.zst)", &["zstd", "zst"]),
    }
}

fn ensure_canonical_extension(mut path: PathBuf, fmt: AccountTransferFormat) -> PathBuf {
    let ext = fmt.extension();
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let suffix = format!(".{ext}");
    if !lower.ends_with(&suffix) {
        let mut os = path.into_os_string();
        os.push(&suffix);
        path = PathBuf::from(os);
    }
    path
}

fn write_atomic_bytes(dest_path: &Path, bytes: &[u8]) -> Result<(), SamError> {
    if let Some(parent) = dest_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        "{}.tmp",
        dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("sam_export")
    );
    let tmp_path = dest_path.with_file_name(tmp_name);
    let mut f = std::fs::File::create(&tmp_path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    if dest_path.exists() {
        std::fs::remove_file(dest_path)?;
    }
    std::fs::rename(&tmp_path, dest_path)?;
    Ok(())
}

/// Opens a native OS Save As dialog and atomically exports all vault accounts in the chosen format.
/// Returns `Ok(success(None))` cleanly when the user cancels the dialog.
#[tauri::command]
pub async fn vault_export_accounts_with_dialog(
    app: AppHandle,
    state: State<'_, SamAppState>,
    format: String,
    include_passwords: bool,
    include_cookies: bool,
) -> Result<SamCommandResponse<Option<ExportTransferResultDto>>, ()> {
    let fmt = match AccountTransferFormat::parse(&format) {
        Ok(f) => f,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let accounts = match store.list().await {
        Ok(v) => v,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if accounts.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Vault has no accounts to export yet",
        )));
    }

    let bytes = match AccountTransferCodec::export_bytes(
        &accounts,
        fmt,
        include_passwords,
        include_cookies,
    ) {
        Ok(b) => b,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let default_dir = state.data_dir.join("Exports");
    let _ = std::fs::create_dir_all(&default_dir);
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let default_name = format!("sam-accounts-{stamp}.{}", fmt.extension());

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    let picked = {
        let (filter_name, exts) = dialog_filter_for(fmt);
        rfd::AsyncFileDialog::new()
            .set_title(format!("Export Accounts (.{})", fmt.extension()))
            .set_directory(&default_dir)
            .set_file_name(&default_name)
            .add_filter(filter_name, exts)
            .save_file()
            .await
            .map(|handle| handle.path().to_path_buf())
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let picked = Some(default_dir.join(&default_name));

    let Some(raw_path) = picked else {
        return Ok(SamCommandResponse::success(None));
    };
    let dest_path = ensure_canonical_extension(raw_path, fmt);
    if let Err(err) = write_atomic_bytes(&dest_path, &bytes) {
        return Ok(SamCommandResponse::failure(err));
    }

    let file_name = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&default_name)
        .to_owned();
    let dto = ExportTransferResultDto {
        file_path: dest_path.display().to_string(),
        file_name: file_name.clone(),
        account_count: accounts.len(),
        size_bytes: bytes.len(),
    };
    state.record_audit(AuditLevel::Info, "transfer", &format!("Exported {} account(s) to {} ({} bytes)", dto.account_count, dto.file_path, dto.size_bytes)).await;
    trigger_sync_signal(app, &state, "account_export");
    Ok(SamCommandResponse::success(Some(dto)))
}

async fn import_transfer_payload(
    app: AppHandle,
    state: &SamAppState,
    fmt: AccountTransferFormat,
    raw_bytes: &[u8],
    file_name: String,
) -> Result<ImportTransferResultDto, SamError> {
    let store = state.require_vault().await?;
    let records = AccountTransferCodec::import_bytes(raw_bytes, fmt)?;
    if records.is_empty() {
        return Err(SamError::invalid_input("No valid accounts were found inside the selected file"));
    }
    let mut imported_count = 0usize;
    for rec in records {
        store.upsert_atomic(rec).await?;
        imported_count += 1;
    }
    state.record_audit(AuditLevel::Info, "transfer", &format!("Imported {imported_count} account(s) from {file_name} (.{})", fmt.extension())).await;
    trigger_sync_signal(app, state, "account_import");
    Ok(ImportTransferResultDto { imported_count, format: fmt.extension().to_owned(), file_name })
}

/// Opens a native OS Open File dialog filtered to `format`, parses accounts, and saves them into the vault.
/// Returns `Ok(success(None))` cleanly when the user cancels the dialog.
#[tauri::command]
pub async fn vault_import_accounts_with_dialog(
    app: AppHandle,
    state: State<'_, SamAppState>,
    format: String,
) -> Result<SamCommandResponse<Option<ImportTransferResultDto>>, ()> {
    let fmt = match AccountTransferFormat::parse(&format) { Ok(f) => f, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    let picked = {
        let default_dir = state.data_dir.join("Exports");
        let (filter_name, exts) = dialog_filter_for(fmt);
        let mut dlg = rfd::AsyncFileDialog::new()
            .set_title(format!("Import Accounts (.{})", fmt.extension()))
            .add_filter(filter_name, exts)
            .add_filter("All Files (*.*)", &["*"]);
        if default_dir.is_dir() { dlg = dlg.set_directory(&default_dir); }
        dlg.pick_file().await.map(|h| h.path().to_path_buf())
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let picked: Option<PathBuf> = None;

    let Some(src_path) = picked else { return Ok(SamCommandResponse::success(None)); };
    let raw_bytes = match std::fs::read(&src_path) {
        Ok(b) => b,
        Err(err) => return Ok(SamCommandResponse::failure(SamError::storage_io(format!("Failed reading selected file: {err}")))),
    };
    let file_name = src_path.file_name().and_then(|n| n.to_str()).unwrap_or("import").to_owned();
    match import_transfer_payload(app, &state, fmt, &raw_bytes, file_name).await {
        Ok(dto) => Ok(SamCommandResponse::success(Some(dto))),
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Imports portable account bytes directly (used by iOS/Android file pickers for all 6 formats).
#[tauri::command]
pub async fn vault_import_accounts_bytes(
    app: AppHandle,
    state: State<'_, SamAppState>,
    format: String,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<SamCommandResponse<ImportTransferResultDto>, ()> {
    if bytes.is_empty() || bytes.len() > 32 * 1024 * 1024 {
        return Ok(SamCommandResponse::failure(SamError::invalid_input("Import file is empty or exceeds 32 MiB limit")));
    }
    let fmt = match AccountTransferFormat::parse(&format) { Ok(f) => f, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let clean_name = if file_name.trim().is_empty() { format!("import.{}", fmt.extension()) } else { file_name.trim().to_owned() };
    Ok(SamCommandResponse::from_result(import_transfer_payload(app, &state, fmt, &bytes, clean_name).await))
}

/// Opens the portable `SAMData/Exports/` directory in the host OS file manager.
#[tauri::command]
pub async fn system_open_exports_folder(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<String>, ()> {
    let dir = state.data_dir.join("Exports");
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return Ok(SamCommandResponse::failure(SamError::storage_io(format!(
            "Failed creating Exports folder: {err}"
        ))));
    }
    #[cfg(target_os = "windows")]
    let spawn_res = std::process::Command::new("explorer.exe").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let spawn_res = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(target_os = "linux")]
    let spawn_res = std::process::Command::new("xdg-open").arg(&dir).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        return Ok(SamCommandResponse::success(dir.display().to_string()));
    }

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    match spawn_res {
        Ok(_) => Ok(SamCommandResponse::success(dir.display().to_string())),
        Err(err) => Ok(SamCommandResponse::failure(SamError::storage_io(format!(
            "Failed opening Exports folder: {err}"
        )))),
    }
}
