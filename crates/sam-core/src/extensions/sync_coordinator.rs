//! End-to-end Chromium extension synchronizer orchestrating archives, link lists, downloads, and unpacked folders.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Track disabled_count separately from active_dirs/active_launch_paths and log disabled count in sync summary.
//! - 1.0.1 (2026-12-16): Delegate archive/folder unpacking and path normalization to source_processor.rs to keep orchestrator compact.
//! - 1.0.0 (2026-12-16): Initial ExtensionSyncCoordinator wiring README bootstrap, multi-format link reader, CRX downloader, magic-byte unpacker, BLAKE3 dedup, and 1-to-1 cleanup.

use crate::error::SamResult;
use crate::extensions::crx_unpacker::ExtensionPackageUnpacker;
use crate::extensions::dedup_registry::ExtensionDedupRegistry;
use crate::extensions::downloader::ExtensionCrxDownloader;
use crate::extensions::link_reader::ExtensionLinkReader;
use crate::extensions::models::{
    ExtensionItemStatus, ExtensionLinkEntry, ExtensionLinkKind, ExtensionLogEntry,
    ExtensionSourceKind, ExtensionSyncSummary,
};
use crate::extensions::readme_bootstrap::ExtensionReadmeBootstrap;
use crate::extensions::source_processor::{
    ArchiveSourceDescriptor, normalize_launch_path, process_archive_file, process_unpacked_folder,
    record_extension_error,
};
use crate::proxy::ReqwestTransportFactory;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const DOWNLOADED_SUBDIR: &str = "downloaded";
const REGISTRY_FILENAME: &str = "extension_registry.json";

/// Coordinates full synchronization of `SAMData/Extensions/` into `SAMData/ExtensionsUnpacked/`.
pub struct ExtensionSyncCoordinator {
    downloader: ExtensionCrxDownloader,
}

impl Default for ExtensionSyncCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionSyncCoordinator {
    /// Creates a new extension sync coordinator with default Chrome Web Store downloader settings.
    pub fn new() -> Self {
        Self {
            downloader: ExtensionCrxDownloader::new(),
        }
    }

    /// Creates a coordinator with a custom [`ExtensionCrxDownloader`] (useful for deterministic tests).
    pub fn with_downloader(downloader: ExtensionCrxDownloader) -> Self {
        Self { downloader }
    }

    /// Scans `source_dir`, downloads missing link `.crx` packages, unpacks & validates `manifest.json`,
    /// deduplicates via BLAKE3, prunes removed sources 1-to-1, and emits structured English logs.
    pub async fn sync_all(
        &self,
        source_dir: &Path,
        unpacked_root: &Path,
        transport_factory: &ReqwestTransportFactory,
    ) -> SamResult<ExtensionSyncSummary> {
        ExtensionReadmeBootstrap::ensure_dir_with_readme(source_dir)?;
        fs::create_dir_all(unpacked_root)?;
        let downloaded_dir = source_dir.join(DOWNLOADED_SUBDIR);
        fs::create_dir_all(&downloaded_dir)?;

        let registry_path = source_dir.join(REGISTRY_FILENAME);
        let mut registry = ExtensionDedupRegistry::load(&registry_path);
        let mut summary = ExtensionSyncSummary::default();
        let mut active_keys = BTreeSet::new();
        let mut seen_hashes = BTreeSet::new();
        let mut seen_links = BTreeSet::new();
        let mut collected_links: Vec<(String, ExtensionLinkEntry)> = Vec::new();

        summary.logs.push(ExtensionLogEntry::info(format!(
            "Scanning extensions folder: {}",
            normalize_launch_path(source_dir)
        )));

        let mut entries: Vec<PathBuf> = fs::read_dir(source_dir)?
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();

        for path in entries {
            let Some(name) = path.file_name().and_then(|n| n.to_str()).map(ToOwned::to_owned) else {
                continue;
            };
            if matches!(name.as_str(), DOWNLOADED_SUBDIR | REGISTRY_FILENAME | "README.txt")
                || name.ends_with(".tmp")
            {
                continue;
            }
            if path.is_dir() {
                process_unpacked_folder(&path, &name, &mut registry, &mut active_keys, &mut seen_hashes, &mut summary);
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();

            if ext == "crx" || ext == "zip" {
                let kind = if ext == "crx" {
                    ExtensionSourceKind::ArchiveCrx
                } else {
                    ExtensionSourceKind::ArchiveZip
                };
                process_archive_file(
                    ArchiveSourceDescriptor {
                        archive_path: &path,
                        track_key: &format!("file:{name}"),
                        source_kind: kind,
                        source_label: &name,
                        store_id: None,
                        link_key: None,
                    },
                    unpacked_root,
                    &mut registry,
                    &mut active_keys,
                    &mut seen_hashes,
                    &mut summary,
                );
            } else if ExtensionLinkReader::is_supported_link_extension(&ext) {
                match ExtensionLinkReader::read_links_from_file(&path) {
                    Ok(links) => {
                        if !links.is_empty() {
                            summary.logs.push(ExtensionLogEntry::info(format!(
                                "Read {} extension link(s) from '{}'",
                                links.len(),
                                name
                            )));
                        }
                        for entry in links {
                            collected_links.push((name.clone(), entry));
                        }
                    }
                    Err(err) => {
                        let msg = format!("Failed reading link list '{}': {}", name, err.message());
                        summary.errors.push(msg.clone());
                        summary.logs.push(ExtensionLogEntry::error(msg));
                    }
                }
            }
        }

        for (file_label, link) in collected_links {
            self.process_link_entry(
                &file_label,
                &link,
                &downloaded_dir,
                unpacked_root,
                transport_factory,
                &mut registry,
                &mut active_keys,
                &mut seen_hashes,
                &mut seen_links,
                &mut summary,
            )
            .await;
        }

        summary.removed_count = registry.prune_stale_entries(&active_keys, unpacked_root);
        if summary.removed_count > 0 {
            summary.logs.push(ExtensionLogEntry::info(format!(
                "Cleaned {} stale unpacked extension folder(s) after source removal",
                summary.removed_count
            )));
        }
        registry.save(&registry_path)?;

        for item in &summary.items {
            if item.status == ExtensionItemStatus::Disabled {
                summary.disabled_count += 1;
            } else if item.status == ExtensionItemStatus::Active
                && item.enabled
                && let Some(dir_str) = &item.unpacked_dir
                && !summary.active_launch_paths.contains(dir_str)
            {
                summary.active_dirs.push(PathBuf::from(dir_str));
                summary.active_launch_paths.push(dir_str.clone());
            }
        }
        summary.logs.push(ExtensionLogEntry::info(format!(
            "Extension sync complete: {} active, {} disabled, {} downloaded, {} unpacked, {} cleaned, {} duplicate(s), {} error(s)",
            summary.active_dirs.len(),
            summary.disabled_count,
            summary.downloaded_count,
            summary.unpacked_count,
            summary.removed_count,
            summary.skipped_duplicates.len(),
            summary.errors.len()
        )));
        Ok(summary)
    }

    #[allow(clippy::too_many_arguments)]
    async fn process_link_entry(
        &self,
        file_label: &str,
        link: &ExtensionLinkEntry,
        downloaded_dir: &Path,
        unpacked_root: &Path,
        transport_factory: &ReqwestTransportFactory,
        registry: &mut ExtensionDedupRegistry,
        active_keys: &mut BTreeSet<String>,
        seen_hashes: &mut BTreeSet<String>,
        seen_links: &mut BTreeSet<String>,
        summary: &mut ExtensionSyncSummary,
    ) {
        let (track_key, source_kind, store_id, target_path) = match link.kind {
            ExtensionLinkKind::Store => {
                let Some(ext_id) = link.extension_id.clone() else { return };
                let path = ExtensionCrxDownloader::store_target_path(downloaded_dir, &ext_id);
                (format!("store:{ext_id}"), ExtensionSourceKind::StoreLink, Some(ext_id), path)
            }
            ExtensionLinkKind::DirectCrx => {
                let key = ExtensionDedupRegistry::direct_link_key(&link.url);
                let path = ExtensionCrxDownloader::direct_target_path(downloaded_dir, &link.url);
                (key, ExtensionSourceKind::DirectCrxLink, None, path)
            }
        };

        if !seen_links.insert(track_key.clone()) {
            let reason = format!("Duplicate link in '{file_label}': {}", link.url);
            summary.skipped_duplicates.push(reason.clone());
            summary.logs.push(ExtensionLogEntry::warn(reason));
            return;
        }

        let need_download = !target_path.is_file()
            || fs::read(&target_path)
                .ok()
                .and_then(|b| ExtensionPackageUnpacker::strip_crx_header(&b).ok().map(|_| ()))
                .is_none();

        let crx_path = if need_download {
            let dl_res = match (&link.kind, &store_id) {
                (ExtensionLinkKind::Store, Some(id)) => {
                    self.downloader.download_store_crx(transport_factory, id, downloaded_dir).await
                }
                _ => {
                    self.downloader.download_direct_crx(transport_factory, &link.url, downloaded_dir).await
                }
            };
            match dl_res {
                Ok(saved) => {
                    summary.downloaded_count += 1;
                    summary.logs.push(ExtensionLogEntry::info(format!(
                        "Downloaded extension archive for '{}' -> {}",
                        link.url,
                        saved.file_name().and_then(|n| n.to_str()).unwrap_or("extension.crx")
                    )));
                    saved
                }
                Err(err) => {
                    record_extension_error(
                        &track_key,
                        source_kind,
                        &link.url,
                        store_id,
                        err.message().to_owned(),
                        summary,
                    );
                    return;
                }
            }
        } else {
            target_path
        };

        process_archive_file(
            ArchiveSourceDescriptor {
                archive_path: &crx_path,
                track_key: &track_key,
                source_kind,
                source_label: &link.url,
                store_id,
                link_key: Some(track_key.clone()),
            },
            unpacked_root,
            registry,
            active_keys,
            seen_hashes,
            summary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_ext_zip(name: &str, version: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut w = ZipWriter::new(&mut cursor);
            w.start_file("manifest.json", SimpleFileOptions::default())?;
            w.write_all(format!(r#"{{"manifest_version":3,"name":"{name}","version":"{version}"}}"#).as_bytes())?;
            w.finish()?;
        }
        Ok(cursor.into_inner())
    }

    #[tokio::test]
    async fn syncs_archives_unpacked_folders_dedups_and_prunes_deleted_sources()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let src = dir.path().join("Extensions");
        let unpacked = dir.path().join("ExtensionsUnpacked");
        fs::create_dir_all(&src)?;

        let zip_a = make_ext_zip("Helper Alpha", "1.2.0")?;
        fs::write(src.join("alpha.zip"), &zip_a)?;
        fs::write(src.join("alpha_dup.zip"), &zip_a)?;

        let folder = src.join("manual_ext");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("manifest.json"), br#"{"manifest_version":3,"name":"Manual Ext","version":"0.9"}"#)?;

        let factory = ReqwestTransportFactory::new(5_000);
        let coord = ExtensionSyncCoordinator::new();
        let report1 = coord.sync_all(&src, &unpacked, &factory).await?;
        assert!(src.join("README.txt").is_file());
        assert_eq!(report1.active_dirs.len(), 2);
        assert_eq!(report1.skipped_duplicates.len(), 1);
        assert!(report1.active_launch_paths.iter().all(|p| !p.contains('\\')));

        fs::remove_file(src.join("alpha.zip"))?;
        fs::remove_file(src.join("alpha_dup.zip"))?;
        let report2 = coord.sync_all(&src, &unpacked, &factory).await?;
        assert_eq!(report2.active_dirs.len(), 1);
        assert_eq!(report2.removed_count, 1);
        Ok(())
    }
}
