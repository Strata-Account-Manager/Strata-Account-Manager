//! Scanner and promoter importing user-installed Chrome Web Store extensions from isolated profiles.
//!
//! Scans `SAMData/profiles/chromium_*/Default/Extensions/<32-char-id>/<version>/manifest.json`,
//! filters built-in Chromium/Chrome/Edge/Brave component extensions, and promotes selected extensions
//! into `SAMData/Extensions/` (via Chrome Web Store link or clean `.zip` packaging fallback).
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Include extracted manifest icon_data_uri on ProfileExtensionCandidate items.
//! - 1.0.0 (2026-12-16): Initial ProfileExtensionImporter supporting multi-profile scanning, component filtering, Web Store link promotion, and ZIP packaging fallback.

use crate::error::{SamError, SamResult};
use crate::extensions::crx_unpacker::ExtensionPackageUnpacker;
use crate::extensions::models::ProfileExtensionCandidate;
use crate::extensions::readme_bootstrap::ExtensionReadmeBootstrap;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Known built-in browser component extension IDs excluded from user-installed profile imports.
const BUILTIN_COMPONENT_EXTENSION_IDS: [&str; 12] = [
    "nmmhkkegccagdldgiimedpiccmgmieda", // Chrome Web Store Payments
    "pkedcjkdefgpdelpbcmbmeomcjbeemfm", // Chrome Media Router
    "ghbmnnjooekpmoecnnnilnnbdlolhkhi", // Google Docs Offline
    "aapocclcgogkmnckokdopfmhonfmgoek", // Google Slides
    "aohghmighlieiainnegkcijnfilokake", // Google Docs
    "felcaaldnbdncclmgdcncolpebgiejap", // Google Sheets
    "pjkljhegncpnkpknbcohdijeoejaedia", // Gmail
    "blpcfgokakmgnkcojhhkbfbldkacnbeo", // YouTube
    "mhjfbmdgcfjbbpaeojofohoefgiehjai", // Chromium PDF Viewer
    "neajdppkdcdipfabeoofebfddakdcjhd", // Google Network Speech
    "nkeimhogjdpnpccoofpliimaahmaaome", // Google Hangouts Services
    "jmjflgjpcpepeafmmgdpfkogkghcpiha", // Edge Built-in PDF / Collections
];

/// Outcome of promoting one profile-installed extension into `SAMData/Extensions/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromoteExtensionResult {
    /// Appended the canonical Chrome Web Store URL to `extension_links.txt`.
    AddedStoreLink {
        /// 32-character extension ID.
        extension_id: String,
        /// Canonical Chrome Web Store URL written to `extension_links.txt`.
        store_url: String,
    },
    /// Packaged the profile's unpacked folder directly into `SAMData/Extensions/imported_*.zip`.
    PackagedZipFallback {
        /// 32-character extension ID.
        extension_id: String,
        /// Created `.zip` file path inside `SAMData/Extensions/`.
        zip_path: PathBuf,
    },
}

/// Discovers and promotes extensions installed manually inside `SAMData/profiles/chromium_*`.
pub struct ProfileExtensionImporter;

impl ProfileExtensionImporter {
    /// Scans all `chromium_*` profiles under `profiles_root` for user-installed extensions not in `already_known_ids`.
    pub fn scan_profiles(
        profiles_root: &Path,
        already_known_ids: &BTreeSet<String>,
    ) -> Vec<ProfileExtensionCandidate> {
        let mut best_by_id: BTreeMap<String, ProfileExtensionCandidate> = BTreeMap::new();
        let Ok(profile_entries) = fs::read_dir(profiles_root) else {
            return Vec::new();
        };

        for entry in profile_entries.flatten() {
            let prof_path = entry.path();
            if !prof_path.is_dir() {
                continue;
            }
            let prof_name = entry.file_name().to_string_lossy().into_owned();
            if !prof_name.starts_with("chromium_") {
                continue;
            }
            let ext_root = prof_path.join("Default").join("Extensions");
            let Ok(ext_ids) = fs::read_dir(&ext_root) else {
                continue;
            };
            for id_entry in ext_ids.flatten() {
                let id_path = id_entry.path();
                if !id_path.is_dir() {
                    continue;
                }
                let ext_id = id_entry.file_name().to_string_lossy().to_ascii_lowercase();
                if !is_valid_chrome_extension_id(&ext_id)
                    || BUILTIN_COMPONENT_EXTENSION_IDS.contains(&ext_id.as_str())
                    || already_known_ids.contains(&ext_id)
                {
                    continue;
                }
                let Some(ver_dir) = pick_latest_version_dir(&id_path) else {
                    continue;
                };
                let Ok(meta) = ExtensionPackageUnpacker::read_manifest_metadata(&ver_dir) else {
                    continue;
                };
                let slug = slugify_name(&meta.name);
                let store_url = format!("https://chromewebstore.google.com/detail/{slug}/{ext_id}");
                let candidate = ProfileExtensionCandidate {
                    extension_id: ext_id.clone(),
                    name: meta.name,
                    version: meta.version,
                    manifest_version: meta.manifest_version,
                    profile_name: prof_name.clone(),
                    source_dir: ver_dir,
                    store_url,
                    icon_data_uri: meta.icon_data_uri,
                };
                let replace = match best_by_id.get(&ext_id) {
                    None => true,
                    Some(prev) => compare_version_strings(&candidate.version, &prev.version).is_gt(),
                };
                if replace {
                    best_by_id.insert(ext_id, candidate);
                }
            }
        }
        best_by_id.into_values().collect()
    }

    /// Promotes a candidate by appending its Chrome Web Store link into `SAMData/Extensions/extension_links.txt`.
    pub fn promote_via_store_link(
        candidate: &ProfileExtensionCandidate,
        extensions_dir: &Path,
    ) -> SamResult<PromoteExtensionResult> {
        ExtensionReadmeBootstrap::append_links(extensions_dir, std::slice::from_ref(&candidate.store_url))?;
        Ok(PromoteExtensionResult::AddedStoreLink {
            extension_id: candidate.extension_id.clone(),
            store_url: candidate.store_url.clone(),
        })
    }

    /// Fallback promoter: packages a profile extension directory into `SAMData/Extensions/imported_<slug>_<id8>.zip`.
    pub fn promote_via_zip_package(
        candidate: &ProfileExtensionCandidate,
        extensions_dir: &Path,
    ) -> SamResult<PromoteExtensionResult> {
        ExtensionReadmeBootstrap::ensure_dir_with_readme(extensions_dir)?;
        let slug = slugify_name(&candidate.name);
        let id_prefix: String = candidate.extension_id.chars().take(8).collect();
        let zip_path = extensions_dir.join(format!("imported_{slug}_{id_prefix}.zip"));
        let tmp_path = zip_path.with_extension("zip.tmp");

        pack_directory_to_zip(&candidate.source_dir, &tmp_path)?;
        if zip_path.exists() {
            let _ = fs::remove_file(&zip_path);
        }
        fs::rename(&tmp_path, &zip_path)?;
        Ok(PromoteExtensionResult::PackagedZipFallback {
            extension_id: candidate.extension_id.clone(),
            zip_path,
        })
    }
}

fn is_valid_chrome_extension_id(id: &str) -> bool {
    id.len() == 32 && id.chars().all(|c| ('a'..='p').contains(&c))
}

fn pick_latest_version_dir(id_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(id_dir).ok()?;
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_dir() && p.join("manifest.json").is_file() {
                Some((e.file_name().to_string_lossy().into_owned(), p))
            } else {
                None
            }
        })
        .collect();
    dirs.sort_by(|a, b| compare_version_strings(&a.0, &b.0));
    dirs.pop().map(|(_, p)| p)
}

fn compare_version_strings(a: &str, b: &str) -> std::cmp::Ordering {
    let parse_parts = |s: &str| -> Vec<u64> {
        s.split(['.', '_', '-'])
            .filter_map(|part| part.parse::<u64>().ok())
            .collect()
    };
    parse_parts(a).cmp(&parse_parts(b)).then_with(|| a.cmp(b))
}

fn slugify_name(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let compact: String = slug
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if compact.is_empty() {
        "extension".to_owned()
    } else {
        compact.chars().take(36).collect()
    }
}

fn pack_directory_to_zip(src_root: &Path, dst_zip: &Path) -> SamResult<()> {
    let out_file = File::create(dst_zip)?;
    let mut writer = ZipWriter::new(out_file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    write_dir_entries_recursive(src_root, src_root, &mut writer, opts)?;
    writer
        .finish()
        .map_err(|err| SamError::storage_io(format!("Failed finalizing imported extension ZIP: {err}")))?;
    Ok(())
}

fn write_dir_entries_recursive(
    root: &Path,
    current: &Path,
    writer: &mut ZipWriter<File>,
    opts: SimpleFileOptions,
) -> SamResult<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(current)?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    let mut buf = [0u8; 32_768];
    for path in entries {
        let Ok(rel) = path.strip_prefix(root) else { continue };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str == "_metadata" || rel_str.starts_with("_metadata/") {
            continue;
        }
        if path.is_dir() {
            write_dir_entries_recursive(root, &path, writer, opts)?;
        } else if path.is_file() {
            writer
                .start_file(&rel_str, opts)
                .map_err(|err| SamError::storage_io(format!("ZIP start_file failed for '{rel_str}': {err}")))?;
            let mut f = File::open(&path)?;
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                writer.write_all(&buf[..n])?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn scans_profile_filters_components_and_promotes_to_zip_and_link() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let profiles = dir.path().join("profiles");
        let ext_root = profiles.join("chromium_acc1").join("Default").join("Extensions");

        // Built-in component extension must be filtered out.
        let comp_dir = ext_root.join("mhjfbmdgcfjbbpaeojofohoefgiehjai").join("1.0_0");
        fs::create_dir_all(&comp_dir)?;
        fs::write(comp_dir.join("manifest.json"), br#"{"manifest_version":3,"name":"PDF","version":"1.0"}"#)?;

        // User-installed Adblock Plus with two versions -> latest must win.
        let abp_old = ext_root.join("cfhdojbkjhnklbpkdaibdccddilifddb").join("4.1.0_0");
        let abp_new = ext_root.join("cfhdojbkjhnklbpkdaibdccddilifddb").join("4.9.2_0");
        fs::create_dir_all(&abp_old)?;
        fs::create_dir_all(&abp_new)?;
        fs::write(abp_old.join("manifest.json"), br#"{"manifest_version":3,"name":"Adblock Plus","version":"4.1.0"}"#)?;
        fs::write(abp_new.join("manifest.json"), br#"{"manifest_version":3,"name":"Adblock Plus","version":"4.9.2"}"#)?;

        let found = ProfileExtensionImporter::scan_profiles(&profiles, &BTreeSet::new());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Adblock Plus");
        assert_eq!(found[0].version, "4.9.2");

        let exts_dir = dir.path().join("Extensions");
        let zip_res = ProfileExtensionImporter::promote_via_zip_package(&found[0], &exts_dir)?;
        match zip_res {
            PromoteExtensionResult::PackagedZipFallback { zip_path, .. } => {
                assert!(zip_path.is_file());
                let raw = fs::read(&zip_path)?;
                let unpacked = dir.path().join("verify_unpack");
                let meta = ExtensionPackageUnpacker::unpack_bytes_to_dir(&raw, &unpacked)?;
                assert_eq!(meta.name, "Adblock Plus");
            }
            _ => return Err("Expected ZIP fallback result".into()),
        }

        let link_res = ProfileExtensionImporter::promote_via_store_link(&found[0], &exts_dir)?;
        assert!(matches!(link_res, PromoteExtensionResult::AddedStoreLink { .. }));
        Ok(())
    }
}
