//! Extensions folder bootstrapper creating `SAMData/Extensions/README.txt` and link list persistence.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Add remove_links to atomically prune failed or removed extension URLs from extension_links.txt.
//! - 1.0.0 (2026-12-16): Initial ExtensionReadmeBootstrap generating 100% English README.txt and appending UI-pasted links into extension_links.txt.

use crate::error::{SamError, SamResult};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Standard user link-list filename written when adding links from the SAM UI or Profile Importer.
pub const UI_LINKS_FILENAME: &str = "extension_links.txt";

/// Standard English instruction file generated automatically inside `SAMData/Extensions/`.
const README_FILENAME: &str = "README.txt";

/// English user guide written to `SAMData/Extensions/README.txt`.
const EXTENSIONS_README_CONTENT: &str = "\
Strata Account Manager (SAM) — Browser Extensions Folder\r\n\
========================================================\r\n\
\r\n\
Drop browser extensions into this folder using ANY of the 3 supported methods:\r\n\
\r\n\
1) Extension Archive Files (.crx or .zip)\r\n\
   - Place .crx (CRX2/CRX3) or plain .zip packages directly in this folder.\r\n\
   - SAM inspects real file magic bytes (Cr24 / PK), defends against Zip Slip,\r\n\
     auto-flattens nested folders, and verifies manifest.json automatically.\r\n\
\r\n\
2) Extension Link Lists (.txt, .log, .md, .docx, or .xlsx)\r\n\
   - Put one link per line (or per spreadsheet cell / document paragraph):\r\n\
     * Chrome Web Store URL:\r\n\
       https://chromewebstore.google.com/detail/<name>/<32-char-id>\r\n\
     * Legacy Chrome Web Store URL:\r\n\
       https://chrome.google.com/webstore/detail/<name>/<32-char-id>\r\n\
     * Direct .crx download URL:\r\n\
       https://cdn.example.net/path/my-extension.crx\r\n\
   - SAM downloads missing .crx files into ./downloaded/, verifies Cr24 magic\r\n\
     bytes, deduplicates by BLAKE3 content hash, and unpacks them automatically.\r\n\
\r\n\
3) Unpacked Extension Folders\r\n\
   - Place a folder containing a valid manifest.json directly inside this folder.\r\n\
\r\n\
Important Browser Compatibility Note (Chrome 137+):\r\n\
- Official Google Chrome 137+ removed the --load-extension command-line flag.\r\n\
- SAM automatically prefers Chromium, Chrome for Testing, Brave, or Microsoft Edge\r\n\
  when extensions are present, and attempts runtime CDP loading (with a clear\r\n\
  warning if rejected) when Google Chrome 137+ is explicitly selected.\r\n\
- Extensions installed manually from Chrome Web Store inside a SAM Chromium\r\n\
  profile can be promoted for all accounts via 'Import Installed From Profile'.\r\n\
- Extension storage (Local, Sync, IndexedDB) syncs two-way across accounts safely\r\n\
  before browser launch and after browser exit.\r\n";

/// Bootstraps `SAMData/Extensions/` with `README.txt` and manages `extension_links.txt`.
pub struct ExtensionReadmeBootstrap;

impl ExtensionReadmeBootstrap {
    /// Ensures `extensions_dir` exists and writes `README.txt` if missing.
    pub fn ensure_dir_with_readme(extensions_dir: &Path) -> SamResult<PathBuf> {
        fs::create_dir_all(extensions_dir)?;
        let readme_path = extensions_dir.join(README_FILENAME);
        if !readme_path.is_file() {
            fs::write(&readme_path, EXTENSIONS_README_CONTENT)?;
        }
        Ok(readme_path)
    }

    /// Appends unique normalized URLs to `SAMData/Extensions/extension_links.txt`, returning how many new lines were added.
    pub fn append_links(extensions_dir: &Path, new_urls: &[String]) -> SamResult<usize> {
        Self::ensure_dir_with_readme(extensions_dir)?;
        let links_path = extensions_dir.join(UI_LINKS_FILENAME);
        let existing_raw = if links_path.is_file() {
            fs::read_to_string(&links_path)?
        } else {
            String::new()
        };

        let mut known: BTreeSet<String> = existing_raw
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_ascii_lowercase)
            .collect();

        let mut to_append = Vec::new();
        for url in new_urls {
            let trimmed = url.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_ascii_lowercase();
            if known.insert(key) {
                to_append.push(trimmed.to_owned());
            }
        }

        if to_append.is_empty() {
            return Ok(0);
        }

        let mut updated = existing_raw;
        if updated.is_empty() {
            updated.push_str("# SAM Managed Browser Extension Links (one URL per line)\n");
        } else if !updated.ends_with('\n') {
            updated.push('\n');
        }
        for line in &to_append {
            updated.push_str(line);
            updated.push('\n');
        }

        let tmp = links_path.with_extension("txt.tmp");
        fs::write(&tmp, updated.as_bytes()).map_err(|err| {
            SamError::storage_io(format!("Failed writing temporary extension links file: {err}"))
        })?;
        if links_path.exists() {
            let _ = fs::remove_file(&links_path);
        }
        fs::rename(&tmp, &links_path).map_err(|err| {
            SamError::storage_io(format!("Failed saving extension_links.txt: {err}"))
        })?;

        Ok(to_append.len())
    }

    /// Atomically removes lines from `SAMData/Extensions/extension_links.txt` matching any token
    /// in `match_tokens` (exact URL case-insensitively, or containing a 32-char store extension ID).
    pub fn remove_links(extensions_dir: &Path, match_tokens: &[String]) -> SamResult<usize> {
        let links_path = extensions_dir.join(UI_LINKS_FILENAME);
        if !links_path.is_file() || match_tokens.is_empty() {
            return Ok(0);
        }
        let lowered: Vec<String> = match_tokens
            .iter()
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        if lowered.is_empty() {
            return Ok(0);
        }

        let existing = fs::read_to_string(&links_path)?;
        let mut kept = Vec::new();
        let mut removed = 0usize;
        for line in existing.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                kept.push(line);
                continue;
            }
            let lc = trimmed.to_ascii_lowercase();
            let matched = lowered.iter().any(|tok| lc == *tok || lc.contains(tok));
            if matched {
                removed += 1;
            } else {
                kept.push(line);
            }
        }
        if removed == 0 {
            return Ok(0);
        }

        let mut updated = kept.join("\n");
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        let tmp = links_path.with_extension("txt.tmp");
        fs::write(&tmp, updated.as_bytes()).map_err(|err| {
            SamError::storage_io(format!("Failed writing temporary extension links file: {err}"))
        })?;
        let _ = fs::remove_file(&links_path);
        fs::rename(&tmp, &links_path).map_err(|err| {
            SamError::storage_io(format!("Failed saving extension_links.txt: {err}"))
        })?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_readme_and_appends_unique_links() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let ext_dir = dir.path().join("Extensions");
        let readme = ExtensionReadmeBootstrap::ensure_dir_with_readme(&ext_dir)?;
        assert!(readme.is_file());
        let text = fs::read_to_string(&readme)?;
        assert!(text.contains("Strata Account Manager"));
        assert!(text.contains("Chrome 137+"));

        let added1 = ExtensionReadmeBootstrap::append_links(
            &ext_dir,
            &[
                "https://chromewebstore.google.com/detail/adblock/cfhdojbkjhnklbpkdaibdccddilifddb"
                    .to_owned(),
            ],
        )?;
        assert_eq!(added1, 1);

        let added2 = ExtensionReadmeBootstrap::append_links(
            &ext_dir,
            &[
                "https://chromewebstore.google.com/detail/adblock/cfhdojbkjhnklbpkdaibdccddilifddb"
                    .to_owned(),
                "https://cdn.example.org/helper.crx".to_owned(),
            ],
        )?;
        assert_eq!(added2, 1);
        Ok(())
    }
}
