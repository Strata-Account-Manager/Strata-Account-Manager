//! Multi-format extension link extractor supporting `.txt`, `.log`, `.md`, `.docx`, and `.xlsx`/`.xlsm`.
//!
//! Parses Chrome Web Store URLs (both `chromewebstore.google.com/detail/...` and legacy
//! `chrome.google.com/webstore/detail/...`, with or without scheme) and direct `.crx` URLs
//! without introducing external document-parsing crates.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial pure-Rust ExtensionLinkReader supporting plain text, OpenXML .docx, and OpenXML .xlsx/.xlsm.

use crate::error::{SamError, SamResult};
use crate::extensions::models::{ExtensionLinkEntry, ExtensionLinkKind};
use regex::Regex;
use std::collections::BTreeSet;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::OnceLock;
use zip::ZipArchive;

const MAX_OFFICE_XML_BYTES: usize = 32 * 1024 * 1024;

static STORE_NEW_RE: OnceLock<Option<Regex>> = OnceLock::new();
static STORE_LEGACY_RE: OnceLock<Option<Regex>> = OnceLock::new();
static DIRECT_CRX_RE: OnceLock<Option<Regex>> = OnceLock::new();

fn store_new_regex() -> Option<&'static Regex> {
    STORE_NEW_RE
        .get_or_init(|| {
            Regex::new(
                r"(?i)(?:https?://)?(?:www\.)?chromewebstore\.google\.com/detail/(?:[^/\s\x22'<>]+/)?([a-p]{32})",
            )
            .ok()
        })
        .as_ref()
}

fn store_legacy_regex() -> Option<&'static Regex> {
    STORE_LEGACY_RE
        .get_or_init(|| {
            Regex::new(
                r"(?i)(?:https?://)?(?:www\.)?chrome\.google\.com/webstore/detail/(?:[^/\s\x22'<>]+/)?([a-p]{32})",
            )
            .ok()
        })
        .as_ref()
}

fn direct_crx_regex() -> Option<&'static Regex> {
    DIRECT_CRX_RE
        .get_or_init(|| Regex::new(r"(?i)https?://[^\s\x22'<>]+\.crx(?:\?[^\s\x22'<>]*)?").ok())
        .as_ref()
}

/// Extracts Chrome Web Store and direct `.crx` extension links from plain text and Office archives.
pub struct ExtensionLinkReader;

impl ExtensionLinkReader {
    /// Returns true if `ext` (lowercase, without leading dot) is a supported link-list file format.
    pub fn is_supported_link_extension(ext: &str) -> bool {
        matches!(ext, "txt" | "log" | "md" | "docx" | "xlsx" | "xlsm")
    }

    /// Reads and extracts extension links from a supported file path on disk.
    pub fn read_links_from_file(path: &Path) -> SamResult<Vec<ExtensionLinkEntry>> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        match ext.as_str() {
            "txt" | "log" | "md" => {
                let raw = fs::read(path)?;
                let text = String::from_utf8_lossy(&raw);
                Ok(Self::extract_links_from_text(&text))
            }
            "docx" => {
                let raw = fs::read(path)?;
                Self::extract_links_from_docx_bytes(&raw)
            }
            "xlsx" | "xlsm" => {
                let raw = fs::read(path)?;
                Self::extract_links_from_xlsx_bytes(&raw)
            }
            _ => Ok(Vec::new()),
        }
    }

    /// Extracts all unique Chrome Web Store and direct `.crx` links from freeform text.
    pub fn extract_links_from_text(text: &str) -> Vec<ExtensionLinkEntry> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(re) = direct_crx_regex() {
                for m in re.find_iter(line) {
                    let url = m.as_str().to_owned();
                    let key = format!("direct:{}", url.to_ascii_lowercase());
                    if seen.insert(key) {
                        out.push(ExtensionLinkEntry {
                            url,
                            kind: ExtensionLinkKind::DirectCrx,
                            extension_id: None,
                        });
                    }
                }
            }
            for store_re in [store_new_regex(), store_legacy_regex()].into_iter().flatten() {
                for cap in store_re.captures_iter(line) {
                    let Some(full) = cap.get(0) else { continue };
                    let Some(id_match) = cap.get(1) else { continue };
                    let ext_id = id_match.as_str().to_ascii_lowercase();
                    if seen.insert(format!("store:{ext_id}")) {
                        out.push(ExtensionLinkEntry {
                            url: normalize_https_url(full.as_str()),
                            kind: ExtensionLinkKind::Store,
                            extension_id: Some(ext_id),
                        });
                    }
                }
            }
        }
        out
    }

    /// Extracts links from an OpenXML `.docx` document (`word/document.xml` paragraphs and hyperlink targets).
    pub fn extract_links_from_docx_bytes(bytes: &[u8]) -> SamResult<Vec<ExtensionLinkEntry>> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|err| SamError::invalid_input(format!("Invalid DOCX link list archive: {err}")))?;
        let mut collected = String::new();
        if let Some(doc_xml) = read_zip_xml_bounded(&mut archive, "word/document.xml")? {
            for para in extract_tag_contents(&doc_xml, "w:p") {
                for run in extract_tag_contents(&para, "w:t") {
                    collected.push_str(&xml_unescape(&run));
                }
                collected.push('\n');
            }
        }
        if let Some(rels_xml) = read_zip_xml_bounded(&mut archive, "word/_rels/document.xml.rels")? {
            for target in extract_attr_values(&rels_xml, "Target") {
                collected.push_str(&xml_unescape(&target));
                collected.push('\n');
            }
        }
        Ok(Self::extract_links_from_text(&collected))
    }

    /// Extracts links from an OpenXML `.xlsx`/`.xlsm` workbook (`sharedStrings.xml`, worksheets, and `.rels`).
    pub fn extract_links_from_xlsx_bytes(bytes: &[u8]) -> SamResult<Vec<ExtensionLinkEntry>> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|err| SamError::invalid_input(format!("Invalid XLSX link list archive: {err}")))?;
        let mut collected = String::new();
        let names: Vec<String> = (0..archive.len())
            .filter_map(|i| archive.by_index(i).ok().map(|e| e.name().to_owned()))
            .collect();

        for name in names {
            let lower = name.to_ascii_lowercase();
            let is_relevant = lower == "xl/sharedstrings.xml"
                || (lower.starts_with("xl/worksheets/") && lower.ends_with(".xml"))
                || (lower.starts_with("xl/worksheets/_rels/") && lower.ends_with(".rels"));
            if !is_relevant {
                continue;
            }
            if let Some(xml) = read_zip_xml_bounded(&mut archive, &name)? {
                if lower.ends_with(".rels") {
                    for target in extract_attr_values(&xml, "Target") {
                        collected.push_str(&xml_unescape(&target));
                        collected.push('\n');
                    }
                } else {
                    for piece in extract_tag_contents(&xml, "t") {
                        collected.push_str(&xml_unescape(&piece));
                        collected.push('\n');
                    }
                }
            }
        }
        Ok(Self::extract_links_from_text(&collected))
    }
}

fn normalize_https_url(raw: &str) -> String {
    if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_owned()
    } else {
        format!("https://{}", raw.trim_start_matches('/'))
    }
}

fn read_zip_xml_bounded(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    entry_name: &str,
) -> SamResult<Option<String>> {
    let mut entry = match archive.by_name(entry_name) {
        Ok(e) => e,
        Err(_) => return Ok(None),
    };
    if entry.size() as usize > MAX_OFFICE_XML_BYTES {
        return Err(SamError::invalid_input(format!(
            "Office XML entry '{entry_name}' exceeds 32 MiB safety cap"
        )));
    }
    let mut xml = String::new();
    entry
        .read_to_string(&mut xml)
        .map_err(|err| SamError::invalid_input(format!("Failed reading '{entry_name}': {err}")))?;
    Ok(Some(xml))
}

fn extract_tag_contents(xml: &str, tag: &str) -> Vec<String> {
    let open_prefix = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let mut blocks = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open_prefix) {
        let after_name = &rest[start + open_prefix.len()..];
        let Some(first_ch) = after_name.chars().next() else { break };
        if !matches!(first_ch, '>' | ' ' | '\t' | '\r' | '\n' | '/') {
            rest = after_name;
            continue;
        }
        let Some(open_end) = after_name.find('>') else { break };
        if after_name[..open_end].ends_with('/') {
            rest = &after_name[open_end + 1..];
            continue;
        }
        let body = &after_name[open_end + 1..];
        let Some(end) = body.find(&close_tag) else { break };
        blocks.push(body[..end].to_owned());
        rest = &body[end + close_tag.len()..];
    }
    blocks
}

fn extract_attr_values(xml: &str, attr_name: &str) -> Vec<String> {
    let needle = format!("{attr_name}=\"");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let Some(end) = after.find('"') else { break };
        out.push(after[..end].to_owned());
        rest = &after[end + 1..];
    }
    out
}

fn xml_unescape(raw: &str) -> String {
    raw.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_zip(entries: &[(&str, &str)]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut w = ZipWriter::new(&mut cursor);
            for (name, body) in entries {
                w.start_file(*name, SimpleFileOptions::default())?;
                w.write_all(body.as_bytes())?;
            }
            w.finish()?;
        }
        Ok(cursor.into_inner())
    }

    #[test]
    fn parses_store_new_legacy_schemeless_and_direct_crx_links() {
        let text = "\
# comment line
chromewebstore.google.com/detail/adblock-plus/cfhdojbkjhnklbpkdaibdccddilifddb
https://chrome.google.com/webstore/detail/ublock/cjpalhdlnbpafiamejdnhcphjbkeiagm
https://cdn.example.net/releases/helper.crx?v=2
";
        let links = ExtensionLinkReader::extract_links_from_text(text);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].kind, ExtensionLinkKind::Store);
        assert_eq!(links[0].extension_id.as_deref(), Some("cfhdojbkjhnklbpkdaibdccddilifddb"));
        assert!(links[0].url.starts_with("https://"));
        assert_eq!(links[1].extension_id.as_deref(), Some("cjpalhdlnbpafiamejdnhcphjbkeiagm"));
        assert_eq!(links[2].kind, ExtensionLinkKind::DirectCrx);
    }

    #[test]
    fn parses_docx_and_xlsx_link_lists() -> Result<(), Box<dyn std::error::Error>> {
        let docx = make_zip(&[(
            "word/document.xml",
            r#"<w:document><w:body><w:p><w:r><w:t>https://chromewebstore.google.com/detail/test/abcdefghijklmnopabcdefghijklmnop</w:t></w:r></w:p></w:body></w:document>"#,
        )])?;
        let docx_links = ExtensionLinkReader::extract_links_from_docx_bytes(&docx)?;
        assert_eq!(docx_links.len(), 1);
        assert_eq!(docx_links[0].extension_id.as_deref(), Some("abcdefghijklmnopabcdefghijklmnop"));

        let xlsx = make_zip(&[
            (
                "xl/sharedStrings.xml",
                r#"<sst><si><t>https://cdn.example.org/ext_one.crx</t></si><si><t>chromewebstore.google.com/detail/ext/ponmlkjihgfedcbaponmlkjihgfedcba</t></si></sst>"#,
            ),
            ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData/></worksheet>"#),
        ])?;
        let xlsx_links = ExtensionLinkReader::extract_links_from_xlsx_bytes(&xlsx)?;
        assert_eq!(xlsx_links.len(), 2);
        Ok(())
    }
}
