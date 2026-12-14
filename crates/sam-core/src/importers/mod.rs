//! Legacy migration importers and 6-format portable account transfer codecs.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-14): Wire tsv_json_codec submodule.
//! - 1.0.4 (2026-12-14): Wire portable_records, docx_codec, and archive_transfer for .tsv, .docx, .json, .zip, .tar.gz, and .zstd transfer.
//! - 1.0.3 (2026-12-13): Wire dedicated json_proxy_parser submodule.
//! - 1.0.2 (2026-12-13): Rename JSON bundle importer modules to generic production identifiers.
//! - 1.0.1 (2026-12-13): Wire split model and INI/games submodules.
//! - 1.0.0 (2026-12-13): Re-export RAM v3 crypto/JSON/INI importer and JSON bundle importer.

mod archive_transfer;
mod docx_codec;
mod json_bundle_importer;
mod json_bundle_models;
mod json_proxy_parser;
mod portable_records;
mod ram_v3_crypto;
mod ram_v3_importer;
mod ram_v3_ini_games;
mod tsv_json_codec;

pub use archive_transfer::AccountTransferCodec;
pub use json_bundle_importer::ExternalJsonBundleImporter;
pub use json_bundle_models::{
    ExternalJsonImportBundle, ImportedProxyAssignment, ImportedProxyEntry, ImportedProxyPool,
};
pub use portable_records::{AccountTransferFormat, PortableAccountRow};
pub use ram_v3_crypto::{
    LIBSODIUM_MODERN_MODERATE, LIBSODIUM_NET_010_MODERATE, LegacyArgonProfile,
    LegacyRamPasswordDecryptor, RAM_V3_DPAPI_ENTROPY, RAM_V3_PASSWORD_HEADER,
};
pub use ram_v3_importer::{
    DpapiUnprotectFn, LegacyRamAccountDataMode, LegacyRamJsonAndIniImporter, RamV3ImportResult,
};
pub use ram_v3_ini_games::{
    LegacyRamGameEntry, ParsedLegacyIni, import_ram_games_json, parse_ram_ini,
};
