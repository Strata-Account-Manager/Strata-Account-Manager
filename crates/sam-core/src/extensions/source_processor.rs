//! Local archive (`.crx`/`.zip`) and unpacked folder processor for extension synchronization.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Honor disabled_keys, populate icon_data_uri/description/derived_id, and emit structured ExtensionFailureDetail entries.
//! - 1.0.0 (2026-12-16): Split archive and unpacked-folder processing plus canonical launch-path normalization from sync_coordinator.rs.

use crate::extensions::crx_unpacker::ExtensionPackageUnpacker;
use crate::extensions::dedup_registry::{ExtensionDedupRegistry, TrackedUnpackedExtension};
use crate::extensions::import_validator::ExtensionImportValidator;
use crate::extensions::models::{
    ExtensionFailureDetail, ExtensionItemStatus, ExtensionLogEntry, ExtensionSourceKind,
    ExtensionSyncSummary, InstalledExtensionRecord,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Input descriptor identifying one local or downloaded `.crx`/`.zip` archive to validate and unpack.
pub struct ArchiveSourceDescriptor<'a> {
    /// Path to the `.crx` or `.zip` file on disk.
    pub archive_path: &'a Path,
    /// Stable tracking key inside `extension_registry.json`.
    pub track_key: &'a str,
    /// Source category (`ArchiveCrx`, `ArchiveZip`, `StoreLink`, `DirectCrxLink`).
    pub source_kind: ExtensionSourceKind,
    /// Display filename or URL label shown in logs and UI.
    pub source_label: &'a str,
    /// Optional 32-character Chrome Web Store ID.
    pub store_id: Option<String>,
    /// Optional link deduplication key recorded after validation succeeds.
    pub link_key: Option<String>,
}

/// Validates, deduplicates (BLAKE3), unpacks, and registers one `.crx`/`.zip` archive.
pub fn process_archive_file(
    desc: ArchiveSourceDescriptor<'_>,
    unpacked_root: &Path,
    registry: &mut ExtensionDedupRegistry,
    active_keys: &mut BTreeSet<String>,
    seen_hashes: &mut BTreeSet<String>,
    summary: &mut ExtensionSyncSummary,
) {
    let bytes = match fs::read(desc.archive_path) {
        Ok(b) => b,
        Err(err) => {
            record_extension_error(desc.track_key, desc.source_kind, desc.source_label, desc.store_id, format!("Read failed: {err}"), summary);
            return;
        }
    };
    let digest = blake3::hash(&bytes).to_hex().to_string();
    if !seen_hashes.insert(digest.clone()) {
        let msg = format!("Skipped duplicate content archive '{}' (BLAKE3 {})", desc.source_label, &digest[..10]);
        summary.skipped_duplicates.push(msg.clone());
        summary.logs.push(ExtensionLogEntry::warn(msg.clone()));
        summary.items.push(InstalledExtensionRecord {
            key: desc.track_key.to_owned(), name: desc.source_label.to_owned(), version: String::new(),
            manifest_version: 0, source_kind: desc.source_kind, source_label: desc.source_label.to_owned(),
            store_id: desc.store_id, content_hash: Some(digest), unpacked_dir: None,
            description: None, icon_data_uri: None, enabled: false, status: ExtensionItemStatus::Duplicate, detail: Some(msg),
        });
        return;
    }

    let stem: String = desc.archive_path.file_stem().and_then(|s| s.to_str()).unwrap_or("ext")
        .chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).take(32).collect();
    let safe_stem = if stem.is_empty() { "ext" } else { &stem };
    let target_dir = unpacked_root.join(format!("{safe_stem}_{}", &digest[..12]));

    let existing_valid = registry
        .entries
        .get(desc.track_key)
        .filter(|prev| prev.content_hash == digest && prev.unpacked_dir.join("manifest.json").is_file())
        .cloned();

    let (unpacked_dir, manifest) = if let Some(prev) = existing_valid {
        let refreshed = ExtensionPackageUnpacker::read_manifest_metadata(&prev.unpacked_dir)
            .unwrap_or(prev.manifest);
        (prev.unpacked_dir, refreshed)
    } else {
        if let Some(prev) = registry.entries.get(desc.track_key)
            && prev.unpacked_dir != target_dir
            && prev.unpacked_dir.starts_with(unpacked_root)
            && prev.unpacked_dir.exists()
        {
            let _ = fs::remove_dir_all(&prev.unpacked_dir);
        }
        match ExtensionPackageUnpacker::unpack_bytes_to_dir(&bytes, &target_dir) {
            Ok(meta) => {
                summary.unpacked_count += 1;
                summary.logs.push(ExtensionLogEntry::info(format!(
                    "Unpacked & verified '{}' v{} (MV{}) from '{}'",
                    meta.name, meta.version, meta.manifest_version, desc.source_label
                )));
                (target_dir, meta)
            }
            Err(err) => {
                record_extension_error(
                    desc.track_key,
                    desc.source_kind,
                    desc.source_label,
                    desc.store_id,
                    err.message().to_owned(),
                    summary,
                );
                return;
            }
        }
    };

    let norm_path = normalize_launch_path(&unpacked_dir);
    let enabled = !registry.is_disabled(desc.track_key);
    let status = if enabled {
        ExtensionItemStatus::Active
    } else {
        ExtensionItemStatus::Disabled
    };
    let effective_id = desc.store_id.or_else(|| manifest.derived_id.clone());
    active_keys.insert(desc.track_key.to_owned());
    registry.record_validated(
        TrackedUnpackedExtension {
            key: desc.track_key.to_owned(),
            source_kind: desc.source_kind,
            source_label: desc.source_label.to_owned(),
            store_id: effective_id.clone(),
            content_hash: digest.clone(),
            unpacked_dir,
            manifest: manifest.clone(),
        },
        desc.link_key,
    );
    summary.items.push(InstalledExtensionRecord {
        key: desc.track_key.to_owned(),
        name: manifest.name,
        version: manifest.version,
        manifest_version: manifest.manifest_version,
        source_kind: desc.source_kind,
        source_label: desc.source_label.to_owned(),
        store_id: effective_id,
        content_hash: Some(digest),
        unpacked_dir: Some(norm_path),
        description: manifest.description,
        icon_data_uri: manifest.icon_data_uri,
        enabled,
        status,
        detail: None,
    });
}

/// Validates and registers an unpacked extension directory dropped directly inside `SAMData/Extensions/`.
pub fn process_unpacked_folder(
    folder_path: &Path,
    folder_name: &str,
    registry: &mut ExtensionDedupRegistry,
    active_keys: &mut BTreeSet<String>,
    seen_hashes: &mut BTreeSet<String>,
    summary: &mut ExtensionSyncSummary,
) {
    let key = format!("folder:{folder_name}");
    let manifest = match ExtensionPackageUnpacker::read_manifest_metadata(folder_path) {
        Ok(m) => m,
        Err(err) => {
            record_extension_error(&key, ExtensionSourceKind::UnpackedFolder, folder_name, None, err.message().to_owned(), summary);
            return;
        }
    };
    let digest = match ExtensionDedupRegistry::hash_directory(folder_path) {
        Ok(h) => h,
        Err(err) => {
            record_extension_error(&key, ExtensionSourceKind::UnpackedFolder, folder_name, None, err.message().to_owned(), summary);
            return;
        }
    };
    if !seen_hashes.insert(digest.clone()) {
        let msg = format!("Skipped duplicate unpacked folder '{folder_name}'");
        summary.skipped_duplicates.push(msg.clone());
        summary.logs.push(ExtensionLogEntry::warn(msg));
        return;
    }

    let norm = normalize_launch_path(folder_path);
    let enabled = !registry.is_disabled(&key);
    let status = if enabled {
        ExtensionItemStatus::Active
    } else {
        ExtensionItemStatus::Disabled
    };
    let effective_id = manifest.derived_id.clone();
    active_keys.insert(key.clone());
    registry.record_validated(
        TrackedUnpackedExtension {
            key: key.clone(),
            source_kind: ExtensionSourceKind::UnpackedFolder,
            source_label: folder_name.to_owned(),
            store_id: effective_id.clone(),
            content_hash: digest.clone(),
            unpacked_dir: folder_path.to_path_buf(),
            manifest: manifest.clone(),
        },
        None,
    );
    summary.logs.push(ExtensionLogEntry::info(format!(
        "Loaded unpacked folder '{}' v{} (MV{})",
        manifest.name, manifest.version, manifest.manifest_version
    )));
    summary.items.push(InstalledExtensionRecord {
        key,
        name: manifest.name,
        version: manifest.version,
        manifest_version: manifest.manifest_version,
        source_kind: ExtensionSourceKind::UnpackedFolder,
        source_label: folder_name.to_owned(),
        store_id: effective_id,
        content_hash: Some(digest),
        unpacked_dir: Some(norm),
        description: manifest.description,
        icon_data_uri: manifest.icon_data_uri,
        enabled,
        status,
        detail: None,
    });
}

/// Appends a structured extension failure entry to both `summary.errors`, `summary.logs`, and `summary.items`.
pub fn record_extension_error(
    key: &str,
    source_kind: ExtensionSourceKind,
    source_label: &str,
    store_id: Option<String>,
    err_msg: String,
    summary: &mut ExtensionSyncSummary,
) {
    let full = format!("{source_label}: {err_msg}");
    let (category, hint) = ExtensionImportValidator::classify_error(&err_msg);
    summary.errors.push(full.clone());
    summary.failure_details.push(ExtensionFailureDetail {
        source_label: source_label.to_owned(),
        category,
        message: err_msg.clone(),
        hint: hint.to_owned(),
    });
    summary.logs.push(ExtensionLogEntry::error(full));
    summary.items.push(InstalledExtensionRecord {
        key: key.to_owned(),
        name: source_label.to_owned(),
        version: String::new(),
        manifest_version: 0,
        source_kind,
        source_label: source_label.to_owned(),
        store_id,
        content_hash: None,
        unpacked_dir: None,
        description: None,
        icon_data_uri: None,
        enabled: false,
        status: ExtensionItemStatus::Error,
        detail: Some(err_msg),
    });
}

/// Converts a directory path into a canonical absolute path with forward slashes (stripping Windows `\\?\`).
pub fn normalize_launch_path(path: &Path) -> String {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = abs.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    stripped.replace('\\', "/")
}
