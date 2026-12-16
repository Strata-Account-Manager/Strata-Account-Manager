//! Magic-byte CRX2/CRX3/ZIP extension unpacker with Zip Slip defense, auto-flattening, and manifest validation.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Enforce required manifest name/version/manifest_version (2 or 3) and extract safe manifest icons + derived extension IDs.
//! - 1.0.0 (2026-12-16): Initial pure-Rust ExtensionPackageUnpacker supporting content-based Cr24/ZIP detection, nested directory flattening, and _locales manifest name resolution.

use crate::error::{SamError, SamResult};
use crate::extensions::icon_extractor::ExtensionIconExtractor;
use crate::extensions::models::ExtensionManifestMeta;
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;

const MAX_ARCHIVE_ENTRIES: usize = 8_192;
const MAX_UNPACKED_BYTES: u64 = 256 * 1024 * 1024;

/// Unpacks CRX2, CRX3, and plain ZIP browser extension archives and validates `manifest.json`.
pub struct ExtensionPackageUnpacker;

impl ExtensionPackageUnpacker {
    /// Strips a CRX2/CRX3 header (detecting real `Cr24` magic bytes first) or returns a plain ZIP slice.
    pub fn strip_crx_header(raw: &[u8]) -> SamResult<&[u8]> {
        if raw.len() >= 4 && &raw[..4] == b"Cr24" {
            if raw.len() < 12 {
                return Err(SamError::invalid_input("Truncated CRX package header"));
            }
            let version = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
            return match version {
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
                        return Err(SamError::invalid_input("CRX2 payload offset exceeds file size"));
                    }
                    Ok(&raw[offset..])
                }
                3 => {
                    let header_len = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
                    let offset = 12usize
                        .checked_add(header_len)
                        .ok_or_else(|| SamError::invalid_input("CRX3 header length overflow"))?;
                    if offset >= raw.len() {
                        return Err(SamError::invalid_input("CRX3 payload offset exceeds file size"));
                    }
                    Ok(&raw[offset..])
                }
                other => Err(SamError::invalid_input(format!(
                    "Unsupported CRX format version {other} (expected 2 or 3)"
                ))),
            };
        }

        if raw.len() >= 4 && &raw[..4] == b"PK\x03\x04" {
            return Ok(raw);
        }

        Err(SamError::invalid_input(
            "Extension archive is neither a valid Cr24 (CRX2/CRX3) package nor a ZIP archive",
        ))
    }

    /// Unpacks `raw` into `dest_dir`, flattens nested root directories, and validates `manifest.json`.
    pub fn unpack_bytes_to_dir(raw: &[u8], dest_dir: &Path) -> SamResult<ExtensionManifestMeta> {
        let zip_slice = Self::strip_crx_header(raw)?;
        let mut archive = ZipArchive::new(Cursor::new(zip_slice))
            .map_err(|err| SamError::invalid_input(format!("Failed opening extension ZIP payload: {err}")))?;

        if archive.len() > MAX_ARCHIVE_ENTRIES {
            return Err(SamError::invalid_input(format!(
                "Extension archive exceeds maximum entry cap ({MAX_ARCHIVE_ENTRIES})"
            )));
        }

        if dest_dir.exists() {
            fs::remove_dir_all(dest_dir)?;
        }
        fs::create_dir_all(dest_dir)?;

        let mut total_written = 0u64;
        for idx in 0..archive.len() {
            let mut entry = archive.by_index(idx).map_err(|err| {
                SamError::storage_io(format!("Failed reading ZIP entry #{idx}: {err}"))
            })?;
            let rel_path = sanitize_zip_entry_path(entry.name())?;
            let out_path = dest_dir.join(rel_path);

            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
                continue;
            }
            total_written = total_written.saturating_add(entry.size());
            if total_written > MAX_UNPACKED_BYTES {
                let _ = fs::remove_dir_all(dest_dir);
                return Err(SamError::invalid_input(
                    "Extension archive exceeds 256 MiB unpacked safety cap",
                ));
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }

        if !dest_dir.join("manifest.json").is_file() {
            flatten_nested_manifest_dir(dest_dir)?;
        }

        match Self::read_manifest_metadata(dest_dir) {
            Ok(meta) => Ok(meta),
            Err(err) => {
                let _ = fs::remove_dir_all(dest_dir);
                Err(err)
            }
        }
    }

    /// Reads and validates `manifest.json` inside an unpacked extension directory, resolving `_locales` names.
    pub fn read_manifest_metadata(ext_dir: &Path) -> SamResult<ExtensionManifestMeta> {
        let manifest_path = ext_dir.join("manifest.json");
        if !manifest_path.is_file() {
            return Err(SamError::invalid_input(
                "Unpacked extension is missing a valid manifest.json at its root",
            ));
        }
        let raw = fs::read_to_string(&manifest_path).map_err(|err| {
            SamError::invalid_input(format!("Failed reading manifest.json: {err}"))
        })?;
        // Strip optional UTF-8 BOM present in some packaged manifests.
        let clean = raw.trim_start_matches('\u{feff}');
        let json: serde_json::Value = serde_json::from_str(clean).map_err(|err| {
            SamError::invalid_input(format!("Malformed manifest.json: {err}"))
        })?;

        let manifest_version = json
            .get("manifest_version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v == 2 || *v == 3)
            .ok_or_else(|| {
                SamError::invalid_input("manifest.json must specify manifest_version 2 or 3")
            })?;
        let version = json
            .get("version")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| SamError::invalid_input("manifest.json is missing version string"))?
            .to_owned();
        let default_locale = json.get("default_locale").and_then(serde_json::Value::as_str);

        let raw_name = json
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| SamError::invalid_input("manifest.json is missing required name field"))?;
        let name = resolve_localized_message(ext_dir, raw_name, default_locale);

        let description = json
            .get("description")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|d| resolve_localized_message(ext_dir, d, default_locale));
        let icon_data_uri = ExtensionIconExtractor::extract_from_manifest(ext_dir, &json);
        let derived_id = ExtensionIconExtractor::derive_id_from_manifest_key(&json);

        Ok(ExtensionManifestMeta {
            name,
            version,
            manifest_version,
            description,
            icon_data_uri,
            derived_id,
        })
    }
}

fn flatten_nested_manifest_dir(dest_dir: &Path) -> SamResult<()> {
    let Some(nested) = find_shallowest_manifest_dir(dest_dir) else {
        return Ok(());
    };
    if nested == dest_dir {
        return Ok(());
    }
    let stage = dest_dir.with_extension("flatten_tmp");
    if stage.exists() {
        fs::remove_dir_all(&stage)?;
    }
    fs::rename(&nested, &stage)?;
    fs::remove_dir_all(dest_dir)?;
    fs::rename(&stage, dest_dir)?;
    Ok(())
}

fn find_shallowest_manifest_dir(root: &Path) -> Option<PathBuf> {
    let mut queue = VecDeque::new();
    queue.push_back(root.to_path_buf());
    while let Some(dir) = queue.pop_front() {
        if dir.join("manifest.json").is_file() {
            return Some(dir);
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name != "__MACOSX" {
                    queue.push_back(path);
                }
            }
        }
    }
    None
}

fn resolve_localized_message(ext_dir: &Path, value: &str, default_locale: Option<&str>) -> String {
    let Some(inner) = value.strip_prefix("__MSG_").and_then(|s| s.strip_suffix("__")) else {
        return value.to_owned();
    };
    let locales_root = ext_dir.join("_locales");
    if !locales_root.is_dir() {
        return value.to_owned();
    }
    let mut candidates = Vec::new();
    if let Some(loc) = default_locale {
        candidates.push(loc.to_owned());
    }
    candidates.push("en".to_owned());
    candidates.push("en_US".to_owned());

    for locale in candidates {
        let path = locales_root.join(locale).join("messages.json");
        let Ok(raw) = fs::read_to_string(&path) else { continue };
        let Ok(serde_json::Value::Object(map)) =
            serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        for (k, v) in &map {
            if k.eq_ignore_ascii_case(inner)
                && let Some(msg) = v.get("message").and_then(serde_json::Value::as_str)
                && !msg.trim().is_empty()
            {
                return msg.trim().to_owned();
            }
        }
    }
    value.to_owned()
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
    fn flattens_nested_zip_resolves_locale_and_blocks_zip_slip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let nested_zip = make_zip(&[
            (
                "wrapper_folder/manifest.json",
                br#"{"manifest_version":3,"name":"__MSG_extName__","version":"2.4.0","default_locale":"en"}"#,
            ),
            (
                "wrapper_folder/_locales/en/messages.json",
                br#"{"extName":{"message":"Adblock Plus"}}"#,
            ),
        ])?;

        let out = dir.path().join("unpacked");
        let meta = ExtensionPackageUnpacker::unpack_bytes_to_dir(&nested_zip, &out)?;
        assert_eq!(meta.name, "Adblock Plus");
        assert_eq!(meta.version, "2.4.0");
        assert_eq!(meta.manifest_version, 3);
        assert!(out.join("manifest.json").is_file());

        // CRX3 wrapper around same ZIP must also unpack identically.
        let mut crx3 = Vec::new();
        crx3.extend_from_slice(b"Cr24");
        crx3.extend_from_slice(&3u32.to_le_bytes());
        crx3.extend_from_slice(&4u32.to_le_bytes());
        crx3.extend_from_slice(&[1, 2, 3, 4]);
        crx3.extend_from_slice(&nested_zip);
        let out_crx = dir.path().join("unpacked_crx3");
        let meta_crx = ExtensionPackageUnpacker::unpack_bytes_to_dir(&crx3, &out_crx)?;
        assert_eq!(meta_crx.name, "Adblock Plus");

        // Zip Slip must fail.
        let evil = make_zip(&[("../../evil.txt", b"bad")])?;
        assert!(ExtensionPackageUnpacker::unpack_bytes_to_dir(&evil, &dir.path().join("evil")).is_err());

        // Missing manifest.json must fail cleanly.
        let no_manifest = make_zip(&[("readme.txt", b"hello")])?;
        assert!(ExtensionPackageUnpacker::unpack_bytes_to_dir(&no_manifest, &dir.path().join("nom")).is_err());
        Ok(())
    }
}
