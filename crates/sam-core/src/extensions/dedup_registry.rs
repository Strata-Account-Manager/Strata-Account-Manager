//! BLAKE3 content deduplication, write-after-validate extension registry, and 1-to-1 unpacked pruning.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Persist per-extension disabled_keys with clean removal pruning.
//! - 1.0.0 (2026-12-16): Initial ExtensionDedupRegistry with BLAKE3 file/directory hashing and strict write-after-validate persistence.

use crate::error::{SamError, SamResult};
use crate::extensions::models::{ExtensionManifestMeta, ExtensionSourceKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// One validated, unpacked extension tracked 1-to-1 inside `extension_registry.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedUnpackedExtension {
    /// Stable tracking key (`file:<name>`, `store:<id>`, `direct:<hash>`, `folder:<name>`).
    pub key: String,
    /// Origin source type.
    pub source_kind: ExtensionSourceKind,
    /// Source display label (filename or URL).
    pub source_label: String,
    /// Optional 32-character Chrome Web Store ID.
    pub store_id: Option<String>,
    /// BLAKE3 hex digest of the source archive or unpacked directory tree.
    pub content_hash: String,
    /// Unpacked directory path ready for Chromium launch (always containing `manifest.json`).
    pub unpacked_dir: PathBuf,
    /// Validated `manifest.json` metadata.
    pub manifest: ExtensionManifestMeta,
}

/// Persistent registry written only after extension packages pass unpack & `manifest.json` validation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionDedupRegistry {
    /// Known validated link keys (`store:<32-id>` or `direct:<blake3>`).
    #[serde(default)]
    pub known_links: BTreeSet<String>,
    /// Known validated BLAKE3 content digests.
    #[serde(default)]
    pub known_content_hashes: BTreeSet<String>,
    /// Active unpacked entries mapped 1-to-1 by tracking key.
    #[serde(default)]
    pub entries: BTreeMap<String, TrackedUnpackedExtension>,
    /// Tracking keys explicitly disabled by the user (excluded from Chromium launch flags).
    #[serde(default)]
    pub disabled_keys: BTreeSet<String>,
}

impl ExtensionDedupRegistry {
    /// Loads `extension_registry.json` from `path`, returning an empty registry if missing or corrupted.
    pub fn load(path: &Path) -> Self {
        if !path.is_file() {
            return Self::default();
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    /// Atomically persists the registry to `path`.
    pub fn save(&self, path: &Path) -> SamResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = serde_json::to_string_pretty(self).map_err(|err| {
            SamError::internal(format!("Failed serializing extension_registry.json: {err}"))
        })?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, encoded.as_bytes())?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Registers a validated entry AFTER unpack and `manifest.json` checks succeed.
    pub fn record_validated(&mut self, entry: TrackedUnpackedExtension, link_key: Option<String>) {
        self.known_content_hashes.insert(entry.content_hash.clone());
        if let Some(lk) = link_key {
            self.known_links.insert(lk);
        }
        self.entries.insert(entry.key.clone(), entry);
    }

    /// Returns true if `key` has been explicitly disabled by the user.
    pub fn is_disabled(&self, key: &str) -> bool {
        self.disabled_keys.contains(key)
    }

    /// Marks `key` as disabled (`true`) or enabled (`false`).
    pub fn set_disabled(&mut self, key: &str, disabled: bool) {
        if disabled {
            self.disabled_keys.insert(key.to_owned());
        } else {
            self.disabled_keys.remove(key);
        }
    }

    /// Removes entries no longer present in `active_keys` and deletes their unpacked folders inside `unpacked_root`.
    pub fn prune_stale_entries(
        &mut self,
        active_keys: &BTreeSet<String>,
        unpacked_root: &Path,
    ) -> usize {
        let stale: Vec<String> = self
            .entries
            .keys()
            .filter(|k| !active_keys.contains(*k))
            .cloned()
            .collect();
        let mut removed = 0usize;
        for key in stale {
            self.disabled_keys.remove(&key);
            if let Some(old) = self.entries.remove(&key) {
                // Only delete directories managed under `unpacked_root`; never delete user unpacked folders in `Extensions/`.
                if old.unpacked_dir.starts_with(unpacked_root) && old.unpacked_dir.exists() {
                    let _ = fs::remove_dir_all(&old.unpacked_dir);
                }
                removed += 1;
            }
        }
        removed
    }

    /// Computes a stable BLAKE3 hex digest for a file on disk using streaming reads.
    pub fn hash_file(path: &Path) -> SamResult<String> {
        let mut file = File::open(path)?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = [0u8; 65_536];
        loop {
            let read = file.read(&mut buf)?;
            if read == 0 {
                break;
            }
            hasher.update(&buf[..read]);
        }
        Ok(hasher.finalize().to_hex().to_string())
    }

    /// Computes a deterministic BLAKE3 hex digest across every file in an unpacked extension directory.
    pub fn hash_directory(root: &Path) -> SamResult<String> {
        let mut files = Vec::new();
        collect_files_sorted(root, &mut files)?;
        files.sort();

        let mut hasher = blake3::Hasher::new();
        let mut buf = [0u8; 32_768];
        for path in files {
            if let Ok(rel) = path.strip_prefix(root) {
                let norm = rel.to_string_lossy().replace('\\', "/");
                hasher.update(norm.as_bytes());
                hasher.update(&[0u8]);
            }
            let Ok(mut file) = File::open(&path) else { continue };
            loop {
                match file.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        hasher.update(&buf[..n]);
                    }
                }
            }
        }
        Ok(hasher.finalize().to_hex().to_string())
    }

    /// Returns a deterministic registry key for a direct `.crx` URL.
    pub fn direct_link_key(url: &str) -> String {
        let digest = blake3::hash(url.trim().as_bytes()).to_hex();
        format!("direct:{}", &digest.as_str()[..16])
    }
}

fn collect_files_sorted(dir: &Path, out: &mut Vec<PathBuf>) -> SamResult<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_sorted(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn hashes_files_dirs_and_prunes_only_managed_unpacked_dirs() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let unpacked_root = dir.path().join("Unpacked");
        let managed = unpacked_root.join("ext_a");
        let user_dir = dir.path().join("Extensions").join("my_unpacked");
        fs::create_dir_all(&managed)?;
        fs::create_dir_all(&user_dir)?;
        fs::write(managed.join("manifest.json"), b"{}")?;
        fs::write(user_dir.join("manifest.json"), b"{}")?;

        let f1 = dir.path().join("a.crx");
        let f2 = dir.path().join("b.crx");
        fs::write(&f1, b"identical-content")?;
        fs::write(&f2, b"identical-content")?;
        assert_eq!(ExtensionDedupRegistry::hash_file(&f1)?, ExtensionDedupRegistry::hash_file(&f2)?);
        assert_eq!(
            ExtensionDedupRegistry::hash_directory(&managed)?,
            ExtensionDedupRegistry::hash_directory(&user_dir)?
        );

        let mut reg = ExtensionDedupRegistry::default();
        let meta = ExtensionManifestMeta {
            name: "Demo".to_owned(),
            version: "1.0".to_owned(),
            manifest_version: 3,
            description: None,
            icon_data_uri: None,
            derived_id: None,
        };
        reg.record_validated(
            TrackedUnpackedExtension {
                key: "file:a.crx".to_owned(),
                source_kind: ExtensionSourceKind::ArchiveCrx,
                source_label: "a.crx".to_owned(),
                store_id: None,
                content_hash: "h1".to_owned(),
                unpacked_dir: managed.clone(),
                manifest: meta.clone(),
            },
            None,
        );
        reg.record_validated(
            TrackedUnpackedExtension {
                key: "folder:my_unpacked".to_owned(),
                source_kind: ExtensionSourceKind::UnpackedFolder,
                source_label: "my_unpacked".to_owned(),
                store_id: None,
                content_hash: "h2".to_owned(),
                unpacked_dir: user_dir.clone(),
                manifest: meta,
            },
            None,
        );

        let removed = reg.prune_stale_entries(&BTreeSet::new(), &unpacked_root);
        assert_eq!(removed, 2);
        assert!(!managed.exists());
        assert!(user_dir.exists());
        Ok(())
    }
}
