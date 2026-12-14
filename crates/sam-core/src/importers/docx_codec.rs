//! Pure-Rust OpenXML `.docx` table writer and reader for portable account transfer.
//!
//! Produces standard Office Open XML `.docx` packages (`[Content_Types].xml`, `_rels/.rels`,
//! `word/document.xml`) viewable in Microsoft Word, LibreOffice Writer, and Google Docs,
//! and imports accounts losslessly back from the WordprocessingML table.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial pure-Rust DOCX encoder and decoder using zip deflate-only.

use crate::error::{SamError, SamResult};
use crate::importers::portable_records::{PortableAccountRow, TRANSFER_COLUMNS};
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const CONTENT_TYPES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

const ROOT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

const MAX_DOCX_XML_BYTES: usize = 32 * 1024 * 1024;

/// Generates a valid `.docx` Word document containing a structured table of accounts.
pub fn encode_docx(rows: &[PortableAccountRow]) -> SamResult<Vec<u8>> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Strata Account Manager — Exported Accounts</w:t></w:r></w:p>
<w:tbl>"#,
    );

    append_xml_row(&mut xml, TRANSFER_COLUMNS.iter().copied());
    for row in rows {
        let cells = row.to_cells();
        append_xml_row(&mut xml, cells.iter().map(String::as_str));
    }
    xml.push_str("</w:tbl><w:sectPr/></w:body></w:document>");

    let cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(cursor);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    write_zip_text(&mut writer, "[Content_Types].xml", CONTENT_TYPES_XML, opts)?;
    write_zip_text(&mut writer, "_rels/.rels", ROOT_RELS_XML, opts)?;
    write_zip_text(&mut writer, "word/document.xml", &xml, opts)?;

    writer
        .finish()
        .map(Cursor::into_inner)
        .map_err(|err| SamError::storage_io(format!("Failed finalizing DOCX archive: {err}")))
}

/// Reads a `.docx` Word document and extracts account rows from its `<w:tbl>` table.
pub fn decode_docx(bytes: &[u8]) -> SamResult<Vec<PortableAccountRow>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|err| SamError::invalid_input(format!("Invalid DOCX archive: {err}")))?;
    let mut doc_entry = archive.by_name("word/document.xml").map_err(|_| {
        SamError::invalid_input("DOCX file is missing required word/document.xml payload")
    })?;
    if doc_entry.size() as usize > MAX_DOCX_XML_BYTES {
        return Err(SamError::invalid_input(
            "DOCX document.xml exceeds 32 MiB safety limit",
        ));
    }
    let mut xml = String::new();
    doc_entry
        .read_to_string(&mut xml)
        .map_err(|err| SamError::invalid_input(format!("Failed reading DOCX XML: {err}")))?;

    let mut rows = Vec::new();
    for (row_idx, tr_body) in extract_tag_blocks(&xml, "w:tr").into_iter().enumerate() {
        let cells: Vec<String> = extract_tag_blocks(&tr_body, "w:tc")
            .into_iter()
            .map(|tc| collect_text_runs(&tc))
            .collect();
        if row_idx == 0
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

fn write_zip_text(
    writer: &mut ZipWriter<Cursor<Vec<u8>>>,
    name: &str,
    content: &str,
    opts: SimpleFileOptions,
) -> SamResult<()> {
    writer
        .start_file(name, opts)
        .map_err(|err| SamError::storage_io(format!("DOCX entry '{name}' failed: {err}")))?;
    writer
        .write_all(content.as_bytes())
        .map_err(|err| SamError::storage_io(format!("DOCX write '{name}' failed: {err}")))
}

fn append_xml_row<'a>(xml: &mut String, cells: impl IntoIterator<Item = &'a str>) {
    xml.push_str("<w:tr>");
    for cell in cells {
        xml.push_str("<w:tc><w:p><w:r><w:t xml:space=\"preserve\">");
        xml.push_str(&xml_escape(cell));
        xml.push_str("</w:t></w:r></w:p></w:tc>");
    }
    xml.push_str("</w:tr>\n");
}

fn extract_tag_blocks(xml: &str, tag: &str) -> Vec<String> {
    let open_prefix = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let mut blocks = Vec::new();
    let mut rest = xml;

    while let Some(start) = rest.find(&open_prefix) {
        let after_name = &rest[start + open_prefix.len()..];
        let Some(open_end) = after_name.find('>') else {
            break;
        };
        let content_start = &after_name[open_end + 1..];
        let Some(end) = content_start.find(&close_tag) else {
            break;
        };
        blocks.push(content_start[..end].to_owned());
        rest = &content_start[end + close_tag.len()..];
    }
    blocks
}

fn collect_text_runs(cell_xml: &str) -> String {
    let mut out = String::new();
    for piece in extract_tag_blocks(cell_xml, "w:t") {
        out.push_str(&xml_unescape(&piece));
    }
    out
}

fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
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
