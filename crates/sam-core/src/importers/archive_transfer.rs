//! Unified 6-format account export/import codec (`.tsv`, `.docx`, `.json`, `.zip`, `.tar.gz`, `.zstd`).
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Import JSON and TSV codecs from dedicated tsv_json_codec.rs module.
//! - 1.0.0 (2026-12-14): Initial AccountTransferCodec implementing TSV, DOCX, JSON, ZIP, POSIX TAR.GZ, and ZSTD round-trip codecs with decompression bomb caps.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::importers::docx_codec::{decode_docx, encode_docx};
use crate::importers::portable_records::{AccountTransferFormat, PortableAccountRow};
use crate::importers::tsv_json_codec::{decode_json, decode_tsv, encode_json, encode_tsv};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const MAX_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;

/// Exports and imports vault accounts across all 6 supported portable formats.
pub struct AccountTransferCodec;

impl AccountTransferCodec {
    /// Serializes `accounts` into raw file bytes for `format`.
    pub fn export_bytes(
        accounts: &[AccountRecord],
        format: AccountTransferFormat,
        include_passwords: bool,
        include_cookies: bool,
    ) -> SamResult<Vec<u8>> {
        let rows: Vec<PortableAccountRow> = accounts
            .iter()
            .map(|r| PortableAccountRow::from_record(r, include_passwords, include_cookies))
            .collect();

        match format {
            AccountTransferFormat::Tsv => Ok(encode_tsv(&rows)),
            AccountTransferFormat::Docx => encode_docx(&rows),
            AccountTransferFormat::Json => encode_json(&rows),
            AccountTransferFormat::Zip => encode_zip_bundle(&rows),
            AccountTransferFormat::TarGz => encode_tar_gz(&rows),
            AccountTransferFormat::Zstd => encode_zstd(&rows),
        }
    }

    /// Parses raw file bytes of `format` into ready-to-save [`AccountRecord`] items.
    pub fn import_bytes(
        bytes: &[u8],
        format: AccountTransferFormat,
    ) -> SamResult<Vec<AccountRecord>> {
        let rows = match format {
            AccountTransferFormat::Tsv => decode_tsv(bytes)?,
            AccountTransferFormat::Docx => decode_docx(bytes)?,
            AccountTransferFormat::Json => decode_json(bytes)?,
            AccountTransferFormat::Zip => decode_zip_bundle(bytes)?,
            AccountTransferFormat::TarGz => decode_tar_gz(bytes)?,
            AccountTransferFormat::Zstd => decode_zstd(bytes)?,
        };
        Ok(rows
            .into_iter()
            .filter_map(PortableAccountRow::into_account_record)
            .collect())
    }

    /// Decodes a Base64 payload from IPC and parses accounts according to `format`.
    pub fn import_base64(
        content_b64: &str,
        format: AccountTransferFormat,
    ) -> SamResult<Vec<AccountRecord>> {
        let raw = BASE64_STD.decode(content_b64.trim()).map_err(|err| {
            SamError::invalid_input(format!("Invalid Base64 upload payload: {err}"))
        })?;
        Self::import_bytes(&raw, format)
    }
}

fn encode_zip_bundle(rows: &[PortableAccountRow]) -> SamResult<Vec<u8>> {
    let json_bytes = encode_json(rows)?;
    let tsv_bytes = encode_tsv(rows);

    let cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(cursor);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    writer
        .start_file("sam_accounts.json", opts)
        .map_err(|err| SamError::storage_io(format!("ZIP start_file failed: {err}")))?;
    writer.write_all(&json_bytes)?;

    writer
        .start_file("sam_accounts.tsv", opts)
        .map_err(|err| SamError::storage_io(format!("ZIP start_file failed: {err}")))?;
    writer.write_all(&tsv_bytes)?;

    writer
        .finish()
        .map(Cursor::into_inner)
        .map_err(|err| SamError::storage_io(format!("ZIP finish failed: {err}")))
}

fn decode_zip_bundle(bytes: &[u8]) -> SamResult<Vec<PortableAccountRow>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|err| SamError::invalid_input(format!("Invalid ZIP archive: {err}")))?;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|err| SamError::invalid_input(format!("Corrupt ZIP entry: {err}")))?;
        let lower = entry.name().to_ascii_lowercase();
        if !lower.ends_with(".json") && !lower.ends_with(".tsv") {
            continue;
        }
        let payload = read_bounded(&mut entry, MAX_DECOMPRESSED_BYTES)?;
        if lower.ends_with(".json") {
            return decode_json(&payload);
        }
        return decode_tsv(&payload);
    }
    Err(SamError::invalid_input(
        "ZIP archive does not contain a .json or .tsv account file",
    ))
}

fn encode_tar_gz(rows: &[PortableAccountRow]) -> SamResult<Vec<u8>> {
    let json_bytes = encode_json(rows)?;
    let tar_bytes = build_ustar_single_file("sam_accounts.json", &json_bytes)?;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&tar_bytes)?;
    encoder
        .finish()
        .map_err(|err| SamError::storage_io(format!("Failed finishing GZIP stream: {err}")))
}

fn decode_tar_gz(bytes: &[u8]) -> SamResult<Vec<PortableAccountRow>> {
    let mut decoder = GzDecoder::new(Cursor::new(bytes));
    let tar_bytes = read_bounded(&mut decoder, MAX_DECOMPRESSED_BYTES)?;
    let mut offset = 0usize;

    while offset + 512 <= tar_bytes.len() {
        let header = &tar_bytes[offset..offset + 512];
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let name = read_cstr(&header[0..100]).to_ascii_lowercase();
        let size_str = read_cstr(&header[124..136]).trim().to_owned();
        let size = usize::from_str_radix(&size_str, 8).unwrap_or(0);
        let data_start = offset + 512;
        let data_end = data_start.saturating_add(size);
        if data_end > tar_bytes.len() {
            return Err(SamError::invalid_input("Truncated TAR entry inside .tar.gz"));
        }
        let slice = &tar_bytes[data_start..data_end];
        if name.ends_with(".json") {
            return decode_json(slice);
        }
        if name.ends_with(".tsv") {
            return decode_tsv(slice);
        }
        let padded = size.div_ceil(512) * 512;
        offset = data_start.saturating_add(padded);
    }
    Err(SamError::invalid_input(
        "TAR.GZ archive does not contain a .json or .tsv account file",
    ))
}

fn build_ustar_single_file(name: &str, payload: &[u8]) -> SamResult<Vec<u8>> {
    if name.len() > 99 {
        return Err(SamError::invalid_input("TAR entry filename exceeds 99 bytes"));
    }
    let mut header = [0u8; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    let size_oct = format!("{:011o}\0", payload.len());
    header[124..136].copy_from_slice(size_oct.as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].copy_from_slice(b"        ");
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");

    let checksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    let cksum_oct = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(cksum_oct.as_bytes());

    let padded_len = payload.len().div_ceil(512) * 512;
    let mut out = Vec::with_capacity(512 + padded_len + 1024);
    out.extend_from_slice(&header);
    out.extend_from_slice(payload);
    out.resize(512 + padded_len + 1024, 0);
    Ok(out)
}

fn encode_zstd(rows: &[PortableAccountRow]) -> SamResult<Vec<u8>> {
    let json_bytes = encode_json(rows)?;
    zstd::stream::encode_all(Cursor::new(json_bytes), 3)
        .map_err(|err| SamError::storage_io(format!("ZSTD compression failed: {err}")))
}

fn decode_zstd(bytes: &[u8]) -> SamResult<Vec<PortableAccountRow>> {
    let mut decoder = zstd::stream::read::Decoder::new(Cursor::new(bytes))
        .map_err(|err| SamError::invalid_input(format!("Invalid ZSTD archive: {err}")))?;
    let raw = read_bounded(&mut decoder, MAX_DECOMPRESSED_BYTES)?;
    if raw.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{')
        || raw.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'[')
    {
        decode_json(&raw)
    } else {
        decode_tsv(&raw)
    }
}

fn read_bounded<R: Read>(reader: &mut R, limit: usize) -> SamResult<Vec<u8>> {
    let mut buf = Vec::new();
    let mut limited = reader.take((limit + 1) as u64);
    limited
        .read_to_end(&mut buf)
        .map_err(|err| SamError::invalid_input(format!("Decompression read failed: {err}")))?;
    if buf.len() > limit {
        return Err(SamError::invalid_input(
            "Decompressed archive exceeds 32 MiB safety limit",
        ));
    }
    Ok(buf)
}

fn read_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::security::SecretString;

    #[test]
    fn round_trips_all_six_export_and_import_formats_losslessly()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut acc1 = AccountRecord::new("ShirozMain", AccountLoginSource::UserPass);
        acc1.user_id = Some(4191951669);
        acc1.display_name = Some("Shiroz".to_owned());
        acc1.alias = "Primary & Dev".to_owned();
        acc1.group = "001 Main".to_owned();
        acc1.password = Some(SecretString::new("Sup3rS3cret!"));
        acc1.security_token = Some(SecretString::new("_|WARNING:-DO-NOT-SHARE-THIS.|_TESTCOOKIE123"));
        acc1.totp_secret = Some(SecretString::new("JBSWY3DPEHPK3PXP"));
        acc1.robux_balance = Some(2500);
        acc1.description = "Line1\tTabbed & <safe>".to_owned();

        let mut acc2 = AccountRecord::new("CookieOnlyAcc", AccountLoginSource::Cookie);
        acc2.security_token = Some(SecretString::new("_|WARNING:-DO-NOT-SHARE-THIS.|_COOKIEONLY999"));
        acc2.group = "002 Alts".to_owned();

        let input = vec![acc1, acc2];
        let formats = [
            AccountTransferFormat::Tsv,
            AccountTransferFormat::Docx,
            AccountTransferFormat::Json,
            AccountTransferFormat::Zip,
            AccountTransferFormat::TarGz,
            AccountTransferFormat::Zstd,
        ];

        for fmt in formats {
            let exported = AccountTransferCodec::export_bytes(&input, fmt, true, true)?;
            assert!(!exported.is_empty(), "format {fmt:?} produced empty output");

            let imported = AccountTransferCodec::import_bytes(&exported, fmt)?;
            assert_eq!(imported.len(), 2, "format {fmt:?} count mismatch");
            assert_eq!(imported[0].username, "ShirozMain");
            assert_eq!(imported[0].user_id, Some(4191951669));
            assert_eq!(imported[0].alias, "Primary & Dev");
            assert_eq!(
                imported[0].password.as_ref().map(SecretString::expose_secret),
                Some("Sup3rS3cret!")
            );
            assert_eq!(
                imported[0].security_token.as_ref().map(SecretString::expose_secret),
                Some("_|WARNING:-DO-NOT-SHARE-THIS.|_TESTCOOKIE123")
            );
            assert_eq!(imported[1].username, "CookieOnlyAcc");
            assert!(imported[1].password.is_none());
        }
        Ok(())
    }
}
