//! Unified 5-OS native Save File location picker and combined Export Accounts tool command.
//!
//! Routes file exports through:
//! - Windows / macOS / Linux: `rfd::AsyncFileDialog::save_file()` + atomic write
//! - Android: Storage Access Framework (`Intent.ACTION_CREATE_DOCUMENT`) via `sam-mobile-browser`
//! - iOS: `UIDocumentPickerViewController(forExporting:asCopy:true)` via `sam-mobile-browser`
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial 5-OS save_bytes_with_os_picker helper and tools_export_accounts_with_dialog command.

use crate::commands::transfer_commands::ExportTransferResultDto;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::{SamError, SamResult};
use sam_core::storage::VaultRepository;
use sam_core::tools::{FormattedExportBundleBuilder, TextExportFormat};
use std::io::Write;
use std::path::Path;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use std::path::PathBuf;
use tauri::{AppHandle, State};
#[cfg(mobile)]
use tauri::Manager;
#[cfg(mobile)]
use tauri_plugin_sam_mobile_browser::{SamMobileBrowserExt, models::SaveMobileFileRequest};
use uuid::Uuid;

/// Location metadata returned after the user chooses a save path across any of the 5 OSes.
pub struct SavedFileLocation {
    /// Human-readable file path or OS document URI.
    pub file_path: String,
    /// Final file name including canonical extension.
    pub file_name: String,
}

/// Parameters controlling the native OS Save File dialog.
pub struct SavePickerSpec<'a> {
    /// Default directory shown on Desktop OSes.
    pub default_dir: &'a Path,
    /// Suggested filename including extension.
    pub default_name: &'a str,
    /// Native dialog window title on Desktop.
    pub dialog_title: &'a str,
    /// Desktop filter label (e.g. `CSV Spreadsheet (*.csv)`).
    pub filter_name: &'a str,
    /// Desktop filter extensions without leading dot.
    pub filter_exts: &'a [&'a str],
    /// Canonical extension enforced when Desktop users omit an extension.
    pub canonical_ext: &'a str,
    /// Standard MIME type passed to Android SAF and iOS document picker.
    pub mime_type: &'a str,
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
fn ensure_extension(mut path: PathBuf, canonical_ext: &str) -> PathBuf {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let suffix = format!(".{canonical_ext}");
    if !lower.ends_with(&suffix) {
        let mut os = path.into_os_string();
        os.push(&suffix);
        path = PathBuf::from(os);
    }
    path
}

fn write_atomic_bytes(dest_path: &Path, bytes: &[u8]) -> SamResult<()> {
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

/// Prompts the user to choose a destination file on Windows, macOS, Linux, Android, or iOS
/// and writes `bytes` safely. Returns `Ok(None)` cleanly if the user cancels the OS picker.
pub async fn save_bytes_with_os_picker(
    app: &AppHandle,
    spec: SavePickerSpec<'_>,
    bytes: &[u8],
) -> SamResult<Option<SavedFileLocation>> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let _ = app;
        let _ = std::fs::create_dir_all(spec.default_dir);
        let picked = rfd::AsyncFileDialog::new()
            .set_title(spec.dialog_title)
            .set_directory(spec.default_dir)
            .set_file_name(spec.default_name)
            .add_filter(spec.filter_name, spec.filter_exts)
            .save_file()
            .await
            .map(|handle| handle.path().to_path_buf());

        let Some(raw_path) = picked else {
            return Ok(None);
        };
        let dest_path = ensure_extension(raw_path, spec.canonical_ext);
        write_atomic_bytes(&dest_path, bytes)?;
        let file_name = dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(spec.default_name)
            .to_owned();
        return Ok(Some(SavedFileLocation {
            file_path: dest_path.display().to_string(),
            file_name,
        }));
    }

    #[cfg(mobile)]
    {
        let staging_root = app
            .path()
            .cache_dir()
            .unwrap_or_else(|_| spec.default_dir.to_path_buf())
            .join("sam-export-staging");
        std::fs::create_dir_all(&staging_root)?;
        let staging_path = staging_root.join(format!("{}-{}", Uuid::new_v4().simple(), spec.default_name));
        write_atomic_bytes(&staging_path, bytes)?;

        let req = SaveMobileFileRequest {
            temp_path: staging_path.display().to_string(),
            default_name: spec.default_name.to_owned(),
            mime_type: spec.mime_type.to_owned(),
        };
        let app_clone = app.clone();
        let res = tokio::task::spawn_blocking(move || {
            app_clone.sam_mobile_browser().save_file(req)
        })
        .await;

        // Always wipe the staged temporary file containing account data immediately after picker finishes.
        let _ = std::fs::remove_file(&staging_path);

        let outcome = match res {
            Ok(Ok(o)) => o,
            Ok(Err(msg)) => return Err(SamError::storage_io(msg)),
            Err(err) => return Err(SamError::internal(format!("Mobile file picker panicked: {err}"))),
        };
        if outcome.cancelled || !outcome.saved {
            return Ok(None);
        }
        let file_name = outcome
            .file_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| spec.default_name.to_owned());
        let file_path = outcome
            .display_path
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| file_name.clone());
        return Ok(Some(SavedFileLocation { file_path, file_name }));
    }

    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "linux",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        let _ = (app, spec, bytes);
        Err(SamError::platform_unsupported("Unsupported host OS for file save picker"))
    }
}

/// Builds a combined multi-account export (`.txt` 5-line report, `.csv`, or `.json`) and opens
/// the native OS Save File picker across all 5 platforms. Returns `None` if user cancels.
#[tauri::command]
pub async fn tools_export_accounts_with_dialog(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_ids: Vec<Uuid>,
    format: String,
    include_passwords: bool,
    include_cookies: bool,
) -> Result<SamCommandResponse<Option<ExportTransferResultDto>>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let mut records = Vec::new();
    for id in &account_ids {
        if let Ok(Some(rec)) = store.get(*id).await {
            records.push(rec);
        }
    }
    if records.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Select at least one account to export",
        )));
    }

    let fmt = match format.trim().to_ascii_lowercase().as_str() {
        "csv" => TextExportFormat::Csv,
        "json" => TextExportFormat::Json,
        _ => TextExportFormat::FiveLineReport,
    };
    let doc = FormattedExportBundleBuilder::build(&records, fmt, include_passwords, include_cookies);
    let (filter_name, filter_exts): (&str, &[&str]) = match fmt {
        TextExportFormat::Csv => ("CSV Spreadsheet (*.csv)", &["csv"]),
        TextExportFormat::Json => ("JSON File (*.json)", &["json"]),
        TextExportFormat::FiveLineReport => ("Text Report (*.txt)", &["txt"]),
    };
    let default_dir = state.data_dir.join("Exports");
    let raw_bytes = doc.content.expose_secret().as_bytes();
    let title = format!("Export {} Account(s) (.{})", doc.account_count, doc.extension);

    let saved = match save_bytes_with_os_picker(
        &app,
        SavePickerSpec {
            default_dir: &default_dir,
            default_name: &doc.default_filename,
            dialog_title: &title,
            filter_name,
            filter_exts,
            canonical_ext: doc.extension,
            mime_type: doc.mime_type,
        },
        raw_bytes,
    )
    .await
    {
        Ok(Some(loc)) => loc,
        Ok(None) => return Ok(SamCommandResponse::success(None)),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let dto = ExportTransferResultDto {
        file_path: saved.file_path.clone(),
        file_name: saved.file_name,
        account_count: doc.account_count,
        size_bytes: raw_bytes.len(),
    };
    state
        .record_audit(
            AuditLevel::Info,
            "tools",
            &format!(
                "Exported {} account(s) via native picker to {} ({} bytes)",
                dto.account_count, dto.file_path, dto.size_bytes
            ),
        )
        .await;
    Ok(SamCommandResponse::success(Some(dto)))
}
