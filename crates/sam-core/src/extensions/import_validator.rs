//! Strict validate-before-accept importer for user-selected extension files, folders, and link lists.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial ExtensionImportValidator validating CRX/ZIP magic & manifest.json, unpacked folders, and link-list files before accepting anything into SAMData/Extensions/.

use crate::error::SamResult;
use crate::extensions::crx_unpacker::ExtensionPackageUnpacker;
use crate::extensions::link_reader::ExtensionLinkReader;
use crate::extensions::models::{ExtensionErrorCategory, ExtensionFailureDetail, ExtensionLogEntry};
use crate::extensions::readme_bootstrap::ExtensionReadmeBootstrap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Batch result emitted after validating and importing candidate filesystem paths.
#[derive(Debug, Clone, Default)]
pub struct ImportValidationBatch {
    /// Number of valid archives, unpacked folders, or link entries accepted into `SAMData/Extensions/`.
    pub imported_count: usize,
    /// Number of already-present identical items skipped without error.
    pub skipped_duplicates: usize,
    /// Structured rejection details rendered inside `ExtensionErrorModal`.
    pub failures: Vec<ExtensionFailureDetail>,
    /// Structured English logs forwarded to Live Console.
    pub logs: Vec<ExtensionLogEntry>,
}

/// Validates user-supplied `.crx`, `.zip`, link lists, or unpacked directories before accepting them.
pub struct ExtensionImportValidator;

impl ExtensionImportValidator {
    /// Classifies an extension error string into a structured category badge + actionable user hint.
    pub fn classify_error(raw_msg: &str) -> (ExtensionErrorCategory, &'static str) {
        let low = raw_msg.to_ascii_lowercase();
        if low.contains("missing a valid manifest.json") || low.contains("missing manifest.json") {
            (
                ExtensionErrorCategory::MissingManifest,
                "Select a Chromium extension archive or unpacked folder containing manifest.json at its root.",
            )
        } else if low.contains("manifest.json") || low.contains("manifest_version") || low.contains("zip slip") {
            (
                ExtensionErrorCategory::InvalidExtension,
                "Verify that manifest.json is valid JSON with name, version, and manifest_version (2 or 3).",
            )
        } else if low.contains("cr24")
            || low.contains("crx")
            || low.contains("zip payload")
            || low.contains("truncated")
            || low.contains("corrupt")
            || low.contains("html")
        {
            (
                ExtensionErrorCategory::CorruptedArchive,
                "Re-download the .crx/.zip package or paste the Chrome Web Store URL directly into SAM.",
            )
        } else if low.contains("http ") || low.contains("download failed") || low.contains("endpoint") {
            (
                ExtensionErrorCategory::DownloadFailed,
                "Confirm the extension is still public on the Chrome Web Store, or import its .crx/.zip file locally.",
            )
        } else if low.contains("cdp") || low.contains("chrome 137") || low.contains("blocked") {
            (
                ExtensionErrorCategory::LoadBlocked,
                "Select Microsoft Edge, Brave, Chromium, or Chrome for Testing in the Browser selector.",
            )
        } else if low.contains("unsupported") || low.contains("no valid chrome web store") {
            (
                ExtensionErrorCategory::UnsupportedFile,
                "Supported formats: .crx, .zip, unpacked folders with manifest.json, and .txt/.log/.md/.docx/.xlsx link lists.",
            )
        } else {
            (
                ExtensionErrorCategory::IoError,
                "Ensure the file is readable and not locked by another program, then retry.",
            )
        }
    }

    /// Validates every path in `paths` and copies ONLY verified extensions/links into `source_dir`.
    pub fn import_paths(
        paths: &[PathBuf],
        source_dir: &Path,
        unpacked_root: &Path,
    ) -> SamResult<ImportValidationBatch> {
        ExtensionReadmeBootstrap::ensure_dir_with_readme(source_dir)?;
        fs::create_dir_all(unpacked_root)?;
        let mut batch = ImportValidationBatch::default();

        for path in paths {
            let label = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| path.display().to_string());

            if !path.exists() {
                push_failure(&mut batch, &label, ExtensionErrorCategory::IoError, "Path does not exist or could not be accessed.");
                continue;
            }
            if path.is_dir() {
                import_unpacked_directory(path, &label, source_dir, &mut batch);
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if ext == "crx" || ext == "zip" {
                import_archive_file(path, &label, source_dir, unpacked_root, &mut batch);
            } else if ExtensionLinkReader::is_supported_link_extension(&ext) {
                import_link_list_file(path, &label, source_dir, &mut batch);
            } else {
                push_failure(
                    &mut batch,
                    &label,
                    ExtensionErrorCategory::UnsupportedFile,
                    format!("Unsupported file type '.{ext}'. Only .crx, .zip, unpacked folders, and link lists are accepted."),
                );
            }
        }
        Ok(batch)
    }
}

fn import_archive_file(
    path: &Path,
    label: &str,
    source_dir: &Path,
    unpacked_root: &Path,
    batch: &mut ImportValidationBatch,
) {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(err) => {
            push_failure(batch, label, ExtensionErrorCategory::IoError, format!("Failed reading archive: {err}"));
            return;
        }
    };
    let stage = unpacked_root.join(format!(".validate_tmp_{}", Uuid::new_v4().simple()));
    let validation = ExtensionPackageUnpacker::unpack_bytes_to_dir(&bytes, &stage);
    let _ = fs::remove_dir_all(&stage);

    let meta = match validation {
        Ok(m) => m,
        Err(err) => {
            let (cat, _) = ExtensionImportValidator::classify_error(err.message());
            push_failure(batch, label, cat, err.message().to_owned());
            return;
        }
    };

    if is_inside_dir(path, source_dir) {
        batch.skipped_duplicates += 1;
        batch.logs.push(ExtensionLogEntry::info(format!("Archive '{label}' is already inside SAMData/Extensions/")));
        return;
    }

    let dest = pick_non_colliding_path(source_dir, label, &bytes);
    if dest.exists() {
        batch.skipped_duplicates += 1;
        batch.logs.push(ExtensionLogEntry::info(format!("Skipped identical archive '{label}' (already imported)")));
        return;
    }
    match fs::write(&dest, &bytes) {
        Ok(()) => {
            batch.imported_count += 1;
            batch.logs.push(ExtensionLogEntry::info(format!(
                "Validated & imported '{}' v{} (MV{}) from '{label}'",
                meta.name, meta.version, meta.manifest_version
            )));
        }
        Err(err) => push_failure(batch, label, ExtensionErrorCategory::IoError, format!("Failed copying archive into Extensions folder: {err}")),
    }
}

fn import_unpacked_directory(
    path: &Path,
    label: &str,
    source_dir: &Path,
    batch: &mut ImportValidationBatch,
) {
    let meta = match ExtensionPackageUnpacker::read_manifest_metadata(path) {
        Ok(m) => m,
        Err(err) => {
            let (cat, _) = ExtensionImportValidator::classify_error(err.message());
            push_failure(batch, label, cat, err.message().to_owned());
            return;
        }
    };
    if is_inside_dir(path, source_dir) {
        batch.skipped_duplicates += 1;
        batch.logs.push(ExtensionLogEntry::info(format!("Folder '{label}' is already inside SAMData/Extensions/")));
        return;
    }
    let safe_name: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .take(48)
        .collect();
    let base_name = if safe_name.is_empty() { "unpacked_ext".to_owned() } else { safe_name };
    let mut dest = source_dir.join(&base_name);
    if dest.exists() {
        dest = source_dir.join(format!("{base_name}_{}", &Uuid::new_v4().simple().to_string()[..6]));
    }
    match copy_dir_recursive(path, &dest) {
        Ok(()) => {
            batch.imported_count += 1;
            batch.logs.push(ExtensionLogEntry::info(format!(
                "Validated & imported unpacked extension folder '{}' v{} (MV{})",
                meta.name, meta.version, meta.manifest_version
            )));
        }
        Err(err) => {
            let _ = fs::remove_dir_all(&dest);
            push_failure(batch, label, ExtensionErrorCategory::IoError, format!("Failed copying folder: {err}"));
        }
    }
}

fn import_link_list_file(path: &Path, label: &str, source_dir: &Path, batch: &mut ImportValidationBatch) {
    match ExtensionLinkReader::read_links_from_file(path) {
        Ok(links) if !links.is_empty() => {
            let urls: Vec<String> = links.into_iter().map(|l| l.url).collect();
            match ExtensionReadmeBootstrap::append_links(source_dir, &urls) {
                Ok(added) => {
                    batch.imported_count += added;
                    batch.skipped_duplicates += urls.len().saturating_sub(added);
                    batch.logs.push(ExtensionLogEntry::info(format!(
                        "Imported {added} new extension link(s) from '{label}'"
                    )));
                }
                Err(err) => push_failure(batch, label, ExtensionErrorCategory::IoError, err.message().to_owned()),
            }
        }
        Ok(_) => push_failure(
            batch,
            label,
            ExtensionErrorCategory::UnsupportedFile,
            "No valid Chrome Web Store or direct .crx URLs were found inside this file.",
        ),
        Err(err) => push_failure(batch, label, ExtensionErrorCategory::CorruptedArchive, err.message().to_owned()),
    }
}

fn push_failure(
    batch: &mut ImportValidationBatch,
    label: &str,
    category: ExtensionErrorCategory,
    message: impl Into<String>,
) {
    let msg = message.into();
    let (_, hint) = ExtensionImportValidator::classify_error(&msg);
    batch.logs.push(ExtensionLogEntry::warn(format!("Rejected extension import '{label}': {msg}")));
    batch.failures.push(ExtensionFailureDetail {
        source_label: label.to_owned(),
        category,
        message: msg,
        hint: hint.to_owned(),
    });
}

fn is_inside_dir(candidate: &Path, parent: &Path) -> bool {
    match (fs::canonicalize(candidate), fs::canonicalize(parent)) {
        (Ok(c), Ok(p)) => c.starts_with(&p),
        _ => false,
    }
}

fn pick_non_colliding_path(dir: &Path, filename: &str, incoming_bytes: &[u8]) -> PathBuf {
    let direct = dir.join(filename);
    if !direct.exists() {
        return direct;
    }
    if fs::read(&direct).ok().as_deref() == Some(incoming_bytes) {
        return direct;
    }
    let stem = Path::new(filename).file_stem().and_then(|s| s.to_str()).unwrap_or("extension");
    let ext = Path::new(filename).extension().and_then(|e| e.to_str()).unwrap_or("crx");
    let short = blake3::hash(incoming_bytes).to_hex();
    dir.join(format!("{stem}_{}.{ext}", &short.as_str()[..8]))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut w = ZipWriter::new(&mut cursor);
            for (name, body) in entries {
                w.start_file(*name, SimpleFileOptions::default())?;
                w.write_all(body)?;
            }
            w.finish()?;
        }
        Ok(cursor.into_inner())
    }

    #[test]
    fn rejects_corrupt_and_missing_manifest_without_polluting_extensions_dir() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let incoming = dir.path().join("incoming");
        let ext_dir = dir.path().join("Extensions");
        let unpacked = dir.path().join("Unpacked");
        fs::create_dir_all(&incoming)?;

        let corrupt = incoming.join("broken.crx");
        fs::write(&corrupt, b"<html>404</html>")?;
        let no_manifest = incoming.join("random.zip");
        fs::write(&no_manifest, make_zip(&[("notes.txt", b"hello")])?)?;
        let unsupported = incoming.join("photo.png");
        fs::write(&unsupported, b"PNG")?;
        let valid = incoming.join("good.zip");
        fs::write(
            &valid,
            make_zip(&[("manifest.json", br#"{"manifest_version":3,"name":"Good Ext","version":"1.0"}"#)])?,
        )?;

        let res = ExtensionImportValidator::import_paths(&[corrupt, no_manifest, unsupported, valid], &ext_dir, &unpacked)?;
        assert_eq!(res.imported_count, 1);
        assert_eq!(res.failures.len(), 3);
        assert!(ext_dir.join("good.zip").is_file());
        assert!(!ext_dir.join("broken.crx").exists());
        assert!(!ext_dir.join("random.zip").exists());
        assert!(!ext_dir.join("photo.png").exists());
        Ok(())
    }
}
