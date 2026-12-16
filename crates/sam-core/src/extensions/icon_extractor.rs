//! Safe manifest icon extraction (`data:` URI) and deterministic Chromium ID derivation.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial ExtensionIconExtractor supporting safe path-contained manifest icons (<=128 KiB) and Chrome DER-key a-p extension ID derivation.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_ICON_BYTES: u64 = 128 * 1024;
const PREFERRED_SIZES: [&str; 5] = ["128", "64", "48", "32", "16"];

/// Extracts small, path-contained icons and optional public-key IDs from unpacked `manifest.json` files.
pub struct ExtensionIconExtractor;

impl ExtensionIconExtractor {
    /// Reads the best declared icon from `manifest_json` inside `ext_dir` as a `data:<mime>;base64,...` URI.
    pub fn extract_from_manifest(ext_dir: &Path, manifest_json: &Value) -> Option<String> {
        let root_canon = fs::canonicalize(ext_dir).ok()?;
        for rel in collect_candidate_icon_paths(manifest_json) {
            if let Some(uri) = read_safe_icon_data_uri(&root_canon, &rel) {
                return Some(uri);
            }
        }
        None
    }

    /// Computes Chromium's 32-character `a-p` extension ID from `manifest.json`'s optional `"key"` field.
    pub fn derive_id_from_manifest_key(manifest_json: &Value) -> Option<String> {
        let raw_key = manifest_json.get("key").and_then(Value::as_str)?.trim();
        if raw_key.is_empty() {
            return None;
        }
        let compact: String = raw_key.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let der_bytes = BASE64.decode(compact.as_bytes()).ok()?;
        if der_bytes.is_empty() {
            return None;
        }
        let digest = Sha256::digest(&der_bytes);
        let mut id = String::with_capacity(32);
        for byte in digest.iter().take(16) {
            let hi = (byte >> 4) & 0x0f;
            let lo = byte & 0x0f;
            id.push((b'a' + hi) as char);
            id.push((b'a' + lo) as char);
        }
        Some(id)
    }
}

fn collect_candidate_icon_paths(json: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    collect_icon_map(json.get("icons"), &mut paths);
    if let Some(action) = json.get("action") {
        collect_icon_field(action.get("default_icon"), &mut paths);
    }
    if let Some(ba) = json.get("browser_action") {
        collect_icon_field(ba.get("default_icon"), &mut paths);
    }
    paths
}

fn collect_icon_field(value: Option<&Value>, out: &mut Vec<String>) {
    match value {
        Some(Value::String(s)) => push_unique(out, s),
        Some(Value::Object(_)) => collect_icon_map(value, out),
        _ => {}
    }
}

fn collect_icon_map(value: Option<&Value>, out: &mut Vec<String>) {
    let Some(map) = value.and_then(Value::as_object) else {
        return;
    };
    for size in PREFERRED_SIZES {
        if let Some(p) = map.get(size).and_then(Value::as_str) {
            push_unique(out, p);
        }
    }
    let mut numeric: Vec<(u32, &str)> = map
        .iter()
        .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v.as_str()?)))
        .collect();
    numeric.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in numeric {
        push_unique(out, p);
    }
}

fn push_unique(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim().trim_start_matches('/');
    if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
        out.push(trimmed.to_owned());
    }
}

fn read_safe_icon_data_uri(root_canon: &Path, raw_rel: &str) -> Option<String> {
    let mut clean = PathBuf::new();
    for comp in Path::new(raw_rel).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        return None;
    }
    let full = root_canon.join(&clean);
    let canon = fs::canonicalize(&full).ok()?;
    if !canon.starts_with(root_canon) || !canon.is_file() {
        return None;
    }
    let meta = fs::metadata(&canon).ok()?;
    if meta.len() == 0 || meta.len() > MAX_ICON_BYTES {
        return None;
    }
    let ext = canon.extension()?.to_str()?.to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    };
    let bytes = fs::read(&canon).ok()?;
    Some(format!("data:{mime};base64,{}", BASE64.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn extracts_contained_icon_blocks_traversal_and_derives_key_id() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let ext_dir = dir.path().join("ext");
        fs::create_dir_all(ext_dir.join("icons"))?;
        let png_stub = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        fs::write(ext_dir.join("icons/icon128.png"), png_stub)?;
        fs::write(dir.path().join("outside.png"), png_stub)?;

        let manifest = serde_json::json!({
            "manifest_version": 3,
            "name": "Demo",
            "version": "1.0.0",
            "key": BASE64.encode(b"sample-public-key-der"),
            "icons": { "128": "icons/icon128.png" }
        });
        let uri = ExtensionIconExtractor::extract_from_manifest(&ext_dir, &manifest);
        assert!(uri.as_deref().is_some_and(|u| u.starts_with("data:image/png;base64,")));

        let evil = serde_json::json!({ "icons": { "128": "../outside.png" } });
        assert!(ExtensionIconExtractor::extract_from_manifest(&ext_dir, &evil).is_none());

        let derived = ExtensionIconExtractor::derive_id_from_manifest_key(&manifest);
        assert!(derived.as_deref().is_some_and(|id| id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))));
        Ok(())
    }
}
