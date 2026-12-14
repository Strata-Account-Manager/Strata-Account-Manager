//! JSON and UTF-8 TSV serializers/parsers for [`PortableAccountRow`] transfer records.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Split JSON and TSV codecs out of portable_records.rs to keep each module concise.

use crate::error::{SamError, SamResult};
use crate::importers::portable_records::{PortableAccountRow, TRANSFER_COLUMNS};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct JsonTransferEnvelope {
    schema_version: u32,
    app: String,
    exported_count: usize,
    accounts: Vec<PortableAccountRow>,
}

/// Encodes rows into a pretty-printed SAM JSON transfer envelope.
pub fn encode_json(rows: &[PortableAccountRow]) -> SamResult<Vec<u8>> {
    let envelope = JsonTransferEnvelope {
        schema_version: 1,
        app: "Strata Account Manager".to_owned(),
        exported_count: rows.len(),
        accounts: rows.to_vec(),
    };
    serde_json::to_vec_pretty(&envelope)
        .map_err(|err| SamError::storage_io(format!("Failed serializing JSON export: {err}")))
}

/// Decodes either a SAM `JsonTransferEnvelope` or a plain JSON array of account rows.
pub fn decode_json(bytes: &[u8]) -> SamResult<Vec<PortableAccountRow>> {
    if let Ok(env) = serde_json::from_slice::<JsonTransferEnvelope>(bytes) {
        return Ok(env.accounts);
    }
    serde_json::from_slice::<Vec<PortableAccountRow>>(bytes)
        .map_err(|err| SamError::invalid_input(format!("Invalid JSON account import file: {err}")))
}

/// Encodes rows into UTF-8 Tab-Separated Values (`.tsv`) with header line.
pub fn encode_tsv(rows: &[PortableAccountRow]) -> Vec<u8> {
    let mut out = String::new();
    out.push_str(&TRANSFER_COLUMNS.join("\t"));
    out.push('\n');
    for row in rows {
        let escaped: Vec<String> = row.to_cells().into_iter().map(escape_tsv_cell).collect();
        out.push_str(&escaped.join("\t"));
        out.push('\n');
    }
    out.into_bytes()
}

/// Decodes UTF-8 Tab-Separated Values (`.tsv`) with or without header row.
pub fn decode_tsv(bytes: &[u8]) -> SamResult<Vec<PortableAccountRow>> {
    let text = std::str::from_utf8(bytes)
        .map_err(|err| SamError::invalid_input(format!("TSV file is not valid UTF-8: {err}")))?;
    let mut rows = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.trim().is_empty() {
            continue;
        }
        let cells: Vec<String> = trimmed.split('\t').map(unescape_tsv_cell).collect();
        if idx == 0
            && cells
                .first()
                .is_some_and(|c| c.eq_ignore_ascii_case("username"))
        {
            continue;
        }
        if let Some(row) = PortableAccountRow::from_cells(&cells) {
            rows.push(row);
        }
    }
    Ok(rows)
}

fn escape_tsv_cell(s: String) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "")
        .replace('\n', "\\n")
}

fn unescape_tsv_cell(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}
