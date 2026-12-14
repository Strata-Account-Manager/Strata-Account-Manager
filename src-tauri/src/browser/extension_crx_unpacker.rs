//! Safe CRX2, CRX3, and ZIP extension unpacker with 1-to-1 manifest synchronization.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial CrxExtensionUnpacker supporting Cr24 v2/v3 headers, Zip Slip defense, and deleted-source cleanup.

use sam_core::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;

/// Synchronized extension entry persisted in `extensions_manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedExtensionEntry {
    /// Source archive filename inside `Extensions/`.
    pub source_filename: String,
    /// BLAKE3 hex digest of the source archive for change detection.
    pub content_hash: String,
    /// Unpacked directory path ready for Chromium `--load-extension`.
    pub unpacked_dir: PathBuf,
}

/// On-disk manifest mapping source archives 1-to-1 with unpacked extension directories.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionSyncManifest {
    /// Map keyed by source filename (`example.crx`, `helper.zip`).
    pub entries: BTreeMap<String, SyncedExtensionEntry>,
}

/// Summary produced after syncing `Extensions/` into `unpacked_root/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionSyncReport {
    /// Active unpacked extension directories ready to load.
    pub active_dirs: Vec<PathBuf>,
    /// Number of archives newly unpacked or updated.
    pub unpacked_count: usize,
    /// Number of stale unpacked directories removed after their source archive was deleted.
    pub removed_count: usize,
}

/// Unpacks CRX2, CRX3, and plain ZIP browser extensions with strict 1-to-1 cleanup.
pub struct CrxExtensionUnpacker;

impl CrxExtensionUnpacker {
    /// Extracts the inner ZIP byte slice from a CRX2 (`Cr24` v2), CRX3 (`Cr24` v3), or plain ZIP buffer.
    pub fn strip_crx_header(raw: &[u8]) -> SamResult<&[u8]> {
        if raw.len() >= 4 && &raw[..4] == b"PK\x03\x04" {
            return Ok(raw);
        }
        if raw.len() < 12 || &raw[..4] != b"Cr24" {
            return Err(SamError::invalid_input(
                "Extension archive is neither a valid ZIP nor a Cr24 CRX2/CRX3 package",
            ));
        }

        let version = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        match version {
            2 => {
                if raw.len() < 16 {
                    return Err(SamError::invalid_input("Truncated CRX2 header"));
                }
                let pub_len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
                let sig_len = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]) as usize;
                let offset = 16usize
                    .checked_add(pub_len)
                    .and_then(|v| v.checked_add(sig_len))
                    .ok_or_else(|| SamError::invalid_input("CRX2 header length overflow"))?;
                if offset >= raw.len() {
                    return Err(SamError::invalid_input("CRX2 payload offset exceeds archive size"));
                }
                Ok(&raw[offset..])
            }
            3 => {
                let header_len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
                let offset = 12usize
                    .checked_add(header_len)
                    .ok_or_else(|| SamError::invalid_input("CRX3 header length overflow"))?;
                if offset >= raw.len() {
                    return Err(SamError::invalid_input("CRX3 payload offset exceeds archive size"));
                }
                Ok(&raw[offset..])
            }
            other => Err(SamError::invalid_input(format!(
                "Unsupported CRX format version {other} (expected 2 or 3)"
            ))),
        }
    }

    /// Unpacks a CRX2/CRX3/ZIP byte buffer safely into `dest_dir`, blocking Zip Slip traversal.
    pub fn unpack_bytes_to_dir(raw: &[u8], dest_dir: &Path) -> SamResult<()> {
        let zip_slice = Self::strip_crx_header(raw)?;
        let cursor = Cursor::new(zip_slice);
        let mut archive = ZipArchive::new(cursor).map_err(|err| {
            SamError::invalid_input(format!("Failed opening extension ZIP payload: {err}"))
        })?;

        if dest_dir.exists() {
            fs::remove_dir_all(dest_dir)?;
        }
        fs::create_dir_all(dest_dir)?;

        for idx in 0..archive.len() {
            let mut entry = archive.by_index(idx).map_err(|err| {
                SamError::storage_io(format!("Failed reading ZIP entry #{idx}: {err}"))
            })?;
            let rel_path = sanitize_zip_entry_path(entry.name())?;
            let out_path = dest_dir.join(rel_path);

            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out_file = File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out_file)?;
            }
        }
        Ok(())
    }

    /// Synchronizes `source_dir` (`Extensions/`) 1-to-1 into `unpacked_root` using `extensions_manifest.json`.
    /// Deleting a `.crx`/`.zip` source file removes its unpacked directory cleanly on the next sync.
    pub fn sync_extensions_directory(
        source_dir: &Path,
        unpacked_root: &Path,
    ) -> SamResult<ExtensionSyncReport> {
        fs::create_dir_all(source_dir)?;
        fs::create_dir_all(unpacked_root)?;

        let manifest_path = unpacked_root.join("extensions_manifest.json");
        let mut manifest: ExtensionSyncManifest = if manifest_path.is_file() {
            let raw = fs::read_to_string(&manifest_path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            ExtensionSyncManifest::default()
        };

        let mut seen_sources = BTreeSet::new();
        let mut unpacked_count = 0usize;

        for entry in fs::read_dir(source_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if ext != "crx" && ext != "zip" {
                continue;
            }
            let Some(filename) = path.file_name().and_then(|n| n.to_str()).map(ToOwned::to_owned) else {
                continue;
            };

            let bytes = fs::read(&path)?;
            let digest = blake3::hash(&bytes).to_hex().to_string();
            let short_hash = &digest[..12];
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("ext")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                .collect::<String>();
            let folder_name = format!("{stem}_{short_hash}");
            let target_dir = unpacked_root.join(folder_name);

            seen_sources.insert(filename.clone());

            let needs_unpack = match manifest.entries.get(&filename) {
                Some(prev) => prev.content_hash != digest || !prev.unpacked_dir.is_dir(),
                None => true,
            };

            if needs_unpack {
                if let Some(prev) = manifest.entries.get(&filename)
                    && prev.unpacked_dir != target_dir
                    && prev.unpacked_dir.exists()
                {
                    let _ = fs::remove_dir_all(&prev.unpacked_dir);
                }
                Self::unpack_bytes_to_dir(&bytes, &target_dir)?;
                manifest.entries.insert(
                    filename.clone(),
                    SyncedExtensionEntry {
                        source_filename: filename,
                        content_hash: digest,
                        unpacked_dir: target_dir,
                    },
                );
                unpacked_count += 1;
            }
        }

        // Remove unpacked folders for any source archives deleted by the user.
        let stale_keys: Vec<String> = manifest
            .entries
            .keys()
            .filter(|k| !seen_sources.contains(*k))
            .cloned()
            .collect();
        let mut removed_count = 0usize;
        for key in stale_keys {
            if let Some(entry) = manifest.entries.remove(&key) {
                if entry.unpacked_dir.exists() {
                    let _ = fs::remove_dir_all(&entry.unpacked_dir);
                }
                removed_count += 1;
            }
        }

        let serialized = serde_json::to_string_pretty(&manifest).map_err(|err| {
            SamError::internal(format!("Failed serializing extensions manifest: {err}"))
        })?;
        fs::write(&manifest_path, serialized)?;

        let active_dirs = manifest
            .entries
            .values()
            .map(|e| e.unpacked_dir.clone())
            .collect();

        Ok(ExtensionSyncReport {
            active_dirs,
            unpacked_count,
            removed_count,
        })
    }
}

fn sanitize_zip_entry_path(raw_name: &str) -> SamResult<PathBuf> {
    let mut clean = PathBuf::new();
    for component in Path::new(raw_name).components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(SamError::invalid_input(format!(
                    "Blocked unsafe Zip Slip path inside extension archive: '{raw_name}'"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(SamError::invalid_input("Empty ZIP entry path"));
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    fn make_zip_bytes(entry_name: &str, body: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            writer.start_file(entry_name, SimpleFileOptions::default())?;
            writer.write_all(body)?;
            writer.finish()?;
        }
        Ok(buf.into_inner())
    }

    #[test]
    fn unpacks_crx2_crx3_blocks_zip_slip_and_cleans_deleted_sources()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let src = dir.path().join("Extensions");
        let unpacked = dir.path().join("Unpacked");
        fs::create_dir_all(&src)?;

        let zip_body = make_zip_bytes("manifest.json", br#"{"manifest_version":3}"#)?;

        // Build CRX2 package (`Cr24` + version 2 + pub_len 4 + sig_len 2 + dummy + zip).
        let mut crx2 = Vec::new();
        crx2.extend_from_slice(b"Cr24");
        crx2.extend_from_slice(&2u32.to_le_bytes());
        crx2.extend_from_slice(&4u32.to_le_bytes());
        crx2.extend_from_slice(&2u32.to_le_bytes());
        crx2.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
        crx2.extend_from_slice(&zip_body);
        fs::write(src.join("helper_v2.crx"), &crx2)?;

        // Build CRX3 package (`Cr24` + version 3 + header_len 5 + dummy + zip).
        let mut crx3 = Vec::new();
        crx3.extend_from_slice(b"Cr24");
        crx3.extend_from_slice(&3u32.to_le_bytes());
        crx3.extend_from_slice(&5u32.to_le_bytes());
        crx3.extend_from_slice(&[9, 8, 7, 6, 5]);
        crx3.extend_from_slice(&zip_body);
        fs::write(src.join("helper_v3.crx"), &crx3)?;

        let first = CrxExtensionUnpacker::sync_extensions_directory(&src, &unpacked)?;
        assert_eq!(first.unpacked_count, 2);
        assert_eq!(first.removed_count, 0);
        assert_eq!(first.active_dirs.len(), 2);
        for d in &first.active_dirs {
            assert!(d.join("manifest.json").is_file());
        }

        // Delete CRX2 source -> sync removes its unpacked directory cleanly!
        let removed_dir = first.active_dirs[0].clone();
        fs::remove_file(src.join("helper_v2.crx"))?;
        let second = CrxExtensionUnpacker::sync_extensions_directory(&src, &unpacked)?;
        assert_eq!(second.removed_count, 1);
        assert_eq!(second.active_dirs.len(), 1);
        assert!(!removed_dir.exists());

        // Zip Slip archive must be rejected.
        let evil_zip = make_zip_bytes("../../escape.txt", b"bad")?;
        assert!(CrxExtensionUnpacker::unpack_bytes_to_dir(&evil_zip, &dir.path().join("evil")).is_err());
        Ok(())
    }
}
