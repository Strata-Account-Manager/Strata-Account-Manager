//! Desktop-only Tauri IPC commands for validated extension imports (File Picker, Folder Picker, Drag & Drop).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial extension_import_commands validating archives, unpacked folders, and link lists before accepting them into SAMData/Extensions/.

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use crate::commands::extension_commands::{build_extensions_status, forward_extension_logs};
use crate::commands::extension_commands::ExtensionsStatusDto;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::extensions::ExtensionFailureDetail;
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use sam_core::extensions::ExtensionImportValidator;
use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
use std::path::PathBuf;
use tauri::State;

/// Combined import outcome returning both validated import counts/failures and refreshed Hub status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionImportResultDto {
    /// Number of valid archives, unpacked folders, or link URLs accepted into `SAMData/Extensions/`.
    pub imported_count: usize,
    /// Number of identical items skipped without error.
    pub skipped_duplicates: usize,
    /// Structured list of rejected/corrupted/unsupported items for `ExtensionErrorModal`.
    pub failures: Vec<ExtensionFailureDetail>,
    /// Fresh post-import status snapshot across all extensions and detected Chromium browsers.
    pub status: ExtensionsStatusDto,
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
async fn run_validated_import(
    state: &SamAppState,
    paths: Vec<PathBuf>,
) -> Result<ExtensionImportResultDto, SamError> {
    let ext_src = state.data_dir.join("Extensions");
    let ext_unpacked = state.data_dir.join("ExtensionsUnpacked");

    let batch = ExtensionImportValidator::import_paths(&paths, &ext_src, &ext_unpacked)?;
    forward_extension_logs(state, &batch.logs).await;

    let status = build_extensions_status(state).await?;
    let mut failures = batch.failures;
    // Also surface any download/unpack failures produced while syncing newly imported link lists.
    for item in &status.summary.failure_details {
        let already = failures
            .iter()
            .any(|f| f.source_label == item.source_label && f.message == item.message);
        if !already {
            failures.push(item.clone());
        }
    }

    Ok(ExtensionImportResultDto {
        imported_count: batch.imported_count,
        skipped_duplicates: batch.skipped_duplicates,
        failures,
        status,
    })
}

/// Opens a native desktop multi-file picker for `.crx`, `.zip`, or link-list files and imports valid packages.
#[tauri::command]
pub async fn extensions_pick_and_import_files(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Option<ExtensionImportResultDto>>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let dlg = rfd::AsyncFileDialog::new()
            .set_title("Import Browser Extensions (.crx, .zip, or Link Lists)")
            .add_filter(
                "Extension Packages & Link Lists",
                &["crx", "zip", "txt", "log", "md", "docx", "xlsx"],
            )
            .add_filter("All Files (*.*)", &["*"]);
        let Some(handles) = dlg.pick_files().await else {
            return Ok(SamCommandResponse::success(None));
        };
        let paths: Vec<PathBuf> = handles.into_iter().map(|h| h.path().to_path_buf()).collect();
        if paths.is_empty() {
            return Ok(SamCommandResponse::success(None));
        }
        match run_validated_import(&state, paths).await {
            Ok(res) => Ok(SamCommandResponse::success(Some(res))),
            Err(err) => Ok(SamCommandResponse::failure(err)),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = state;
        Ok(SamCommandResponse::failure(SamError::platform_unsupported(
            "Browser extension management is only available on Desktop platforms",
        )))
    }
}

/// Opens a native desktop folder picker for an unpacked Chromium extension directory and validates `manifest.json`.
#[tauri::command]
pub async fn extensions_pick_and_import_folder(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Option<ExtensionImportResultDto>>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let dlg = rfd::AsyncFileDialog::new()
            .set_title("Import Unpacked Browser Extension Folder (must contain manifest.json)");
        let Some(handle) = dlg.pick_folder().await else {
            return Ok(SamCommandResponse::success(None));
        };
        let paths = vec![handle.path().to_path_buf()];
        match run_validated_import(&state, paths).await {
            Ok(res) => Ok(SamCommandResponse::success(Some(res))),
            Err(err) => Ok(SamCommandResponse::failure(err)),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = state;
        Ok(SamCommandResponse::failure(SamError::platform_unsupported(
            "Browser extension management is only available on Desktop platforms",
        )))
    }
}

/// Validates and imports one or more filesystem paths dropped onto SAM's Desktop Extensions Hub.
#[tauri::command]
pub async fn extensions_import_dropped_paths(
    state: State<'_, SamAppState>,
    paths: Vec<String>,
) -> Result<SamCommandResponse<ExtensionImportResultDto>, ()> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        let clean: Vec<PathBuf> = paths
            .into_iter()
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .collect();
        if clean.is_empty() {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(
                "No dropped files or folders were provided",
            )));
        }
        Ok(SamCommandResponse::from_result(
            run_validated_import(&state, clean).await,
        ))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (state, paths);
        Ok(SamCommandResponse::failure(SamError::platform_unsupported(
            "Browser extension drag-and-drop import is only available on Desktop platforms",
        )))
    }
}
