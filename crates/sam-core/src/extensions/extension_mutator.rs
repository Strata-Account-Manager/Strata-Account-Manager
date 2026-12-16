//! Extension lifecycle mutations: Enable/Disable toggle, 1-to-1 removal, and clean profile promotion.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial ExtensionMutator supporting per-extension enable/disable, 1-to-1 clean deletion, and store-first profile promotion with zero leftover 404 URLs.

use crate::error::SamResult;
use crate::extensions::dedup_registry::ExtensionDedupRegistry;
use crate::extensions::downloader::ExtensionCrxDownloader;
use crate::extensions::models::{
    ExtensionLogEntry, ExtensionSyncSummary, ProfileExtensionCandidate,
};
use crate::extensions::profile_importer::ProfileExtensionImporter;
use crate::extensions::readme_bootstrap::ExtensionReadmeBootstrap;
use crate::extensions::sync_coordinator::ExtensionSyncCoordinator;
use crate::proxy::ReqwestTransportFactory;
use std::fs;
use std::path::Path;

const REGISTRY_FILENAME: &str = "extension_registry.json";
const DOWNLOADED_SUBDIR: &str = "downloaded";

/// Report returned after promoting one or more profile-installed extensions into `SAMData/Extensions/`.
#[derive(Debug, Clone)]
pub struct ProfilePromoteReport {
    /// Count of extensions successfully fetched from the official Chrome Web Store.
    pub promoted_via_store: usize,
    /// Count of unlisted/custom extensions packaged locally as `.zip` without leaving a 404 store URL.
    pub promoted_via_zip: usize,
    /// Structured English logs describing each promotion decision.
    pub logs: Vec<ExtensionLogEntry>,
    /// Full post-promotion synchronization summary.
    pub summary: ExtensionSyncSummary,
}

/// Performs safe atomic mutations on `SAMData/Extensions/` and `extension_registry.json`.
pub struct ExtensionMutator;

impl ExtensionMutator {
    /// Enables or disables a tracked extension key without deleting its source archive or folder.
    pub fn set_enabled(source_dir: &Path, key: &str, enabled: bool) -> SamResult<()> {
        let reg_path = source_dir.join(REGISTRY_FILENAME);
        let mut reg = ExtensionDedupRegistry::load(&reg_path);
        reg.set_disabled(key, !enabled);
        reg.save(&reg_path)
    }

    /// Removes an extension 1-to-1 (its source archive/folder/link, cached `.crx`, managed unpacked
    /// directory, and registry/disabled state).
    pub fn remove_extension(source_dir: &Path, unpacked_root: &Path, key: &str) -> SamResult<bool> {
        let reg_path = source_dir.join(REGISTRY_FILENAME);
        let mut reg = ExtensionDedupRegistry::load(&reg_path);
        let tracked = reg.entries.remove(key);
        reg.disabled_keys.remove(key);

        let mut deleted_any = tracked.is_some();

        if let Some(filename) = key.strip_prefix("file:") {
            let file_path = source_dir.join(filename);
            if file_path.is_file() && fs::remove_file(&file_path).is_ok() {
                deleted_any = true;
            }
        } else if let Some(folder_name) = key.strip_prefix("folder:") {
            let folder_path = source_dir.join(folder_name);
            if folder_path.is_dir() && fs::remove_dir_all(&folder_path).is_ok() {
                deleted_any = true;
            }
        } else if let Some(store_id) = key.strip_prefix("store:") {
            let mut tokens = vec![store_id.to_owned()];
            if let Some(entry) = &tracked {
                tokens.push(entry.source_label.clone());
            }
            if ExtensionReadmeBootstrap::remove_links(source_dir, &tokens).unwrap_or(0) > 0 {
                deleted_any = true;
            }
            let cached_crx = ExtensionCrxDownloader::store_target_path(&source_dir.join(DOWNLOADED_SUBDIR), store_id);
            if cached_crx.is_file() && fs::remove_file(&cached_crx).is_ok() {
                deleted_any = true;
            }
            reg.known_links.remove(key);
        } else if key.starts_with("direct:") {
            if let Some(entry) = &tracked {
                let tokens = vec![entry.source_label.clone()];
                if ExtensionReadmeBootstrap::remove_links(source_dir, &tokens).unwrap_or(0) > 0 {
                    deleted_any = true;
                }
                let cached = ExtensionCrxDownloader::direct_target_path(
                    &source_dir.join(DOWNLOADED_SUBDIR),
                    &entry.source_label,
                );
                if cached.is_file() && fs::remove_file(&cached).is_ok() {
                    deleted_any = true;
                }
            }
            reg.known_links.remove(key);
        }

        if let Some(entry) = tracked {
            if entry.unpacked_dir.starts_with(unpacked_root) && entry.unpacked_dir.exists() {
                let _ = fs::remove_dir_all(&entry.unpacked_dir);
                deleted_any = true;
            }
            reg.known_content_hashes.remove(&entry.content_hash);
        }

        reg.save(&reg_path)?;
        Ok(deleted_any)
    }

    /// Promotes profile-installed extensions by probing the official Chrome Web Store `.crx` endpoint
    /// FIRST, and cleanly falling back to local `.zip` packaging (removing any stale store URL) when
    /// the extension is unlisted or returns HTTP 404 — eliminating recurring 404 errors on future syncs.
    pub async fn promote_profile_candidates(
        source_dir: &Path,
        unpacked_root: &Path,
        candidates: &[ProfileExtensionCandidate],
        transport_factory: &ReqwestTransportFactory,
    ) -> SamResult<ProfilePromoteReport> {
        ExtensionReadmeBootstrap::ensure_dir_with_readme(source_dir)?;
        let downloaded_dir = source_dir.join(DOWNLOADED_SUBDIR);
        fs::create_dir_all(&downloaded_dir)?;

        let downloader = ExtensionCrxDownloader::new();
        let mut promoted_via_store = 0usize;
        let mut promoted_via_zip = 0usize;
        let mut logs = Vec::new();

        for cand in candidates {
            match downloader
                .download_store_crx(transport_factory, &cand.extension_id, &downloaded_dir)
                .await
            {
                Ok(_) => {
                    let _ = ExtensionReadmeBootstrap::append_links(source_dir, std::slice::from_ref(&cand.store_url));
                    promoted_via_store += 1;
                    logs.push(ExtensionLogEntry::info(format!(
                        "Promoted profile extension '{}' v{} ({}) via Chrome Web Store",
                        cand.name, cand.version, cand.extension_id
                    )));
                }
                Err(_) => {
                    // Clean any preexisting failing store URL before packaging the local ZIP copy.
                    let tokens = vec![cand.extension_id.clone(), cand.store_url.clone()];
                    let _ = ExtensionReadmeBootstrap::remove_links(source_dir, &tokens);
                    match ProfileExtensionImporter::promote_via_zip_package(cand, source_dir) {
                        Ok(_) => {
                            promoted_via_zip += 1;
                            logs.push(ExtensionLogEntry::warn(format!(
                                "Store download unavailable for '{}' v{} ({}); packaged local profile copy as ZIP (no 404 URL kept)",
                                cand.name, cand.version, cand.extension_id
                            )));
                        }
                        Err(err) => {
                            logs.push(ExtensionLogEntry::error(format!(
                                "Failed promoting profile extension '{}' v{}: {}",
                                cand.name, cand.version, err.message()
                            )));
                        }
                    }
                }
            }
        }

        let summary = ExtensionSyncCoordinator::new()
            .sync_all(source_dir, unpacked_root, transport_factory)
            .await?;

        Ok(ProfilePromoteReport {
            promoted_via_store,
            promoted_via_zip,
            logs,
            summary,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_zip(name: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut w = ZipWriter::new(&mut cursor);
            w.start_file("manifest.json", SimpleFileOptions::default())?;
            w.write_all(format!(r#"{{"manifest_version":3,"name":"{name}","version":"1.0.0"}}"#).as_bytes())?;
            w.finish()?;
        }
        Ok(cursor.into_inner())
    }

    #[tokio::test]
    async fn toggles_disabled_state_and_removes_extension_one_to_one() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let ext_dir = dir.path().join("Extensions");
        let unpacked = dir.path().join("Unpacked");
        fs::create_dir_all(&ext_dir)?;
        fs::write(ext_dir.join("demo.zip"), make_zip("Demo Toggle")?)?;

        let factory = ReqwestTransportFactory::new(5_000);
        let s1 = ExtensionSyncCoordinator::new().sync_all(&ext_dir, &unpacked, &factory).await?;
        assert_eq!(s1.active_launch_paths.len(), 1);

        ExtensionMutator::set_enabled(&ext_dir, "file:demo.zip", false)?;
        let s2 = ExtensionSyncCoordinator::new().sync_all(&ext_dir, &unpacked, &factory).await?;
        assert_eq!(s2.active_launch_paths.len(), 0);
        assert_eq!(s2.disabled_count, 1);

        assert!(ExtensionMutator::remove_extension(&ext_dir, &unpacked, "file:demo.zip")?);
        assert!(!ext_dir.join("demo.zip").exists());
        let s3 = ExtensionSyncCoordinator::new().sync_all(&ext_dir, &unpacked, &factory).await?;
        assert_eq!(s3.items.len(), 0);
        Ok(())
    }
}
