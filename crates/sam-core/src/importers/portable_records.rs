//! Portable account transfer data schema and record conversion helpers.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Preserve optional HBA private key and companion session cookies in JSON/ZIP/TAR.GZ/ZSTD backups when include_cookies is enabled.
//! - 1.0.2 (2026-12-14): Move JSON and TSV codecs into tsv_json_codec.rs to stay strictly under 300 lines.
//! - 1.0.1 (2026-12-14): Align robux_balance type to Option<u64> matching AccountRecord.
//! - 1.0.0 (2026-12-14): Initial AccountTransferFormat, PortableAccountRow, TSV codec, and JSON codec.

use crate::account::{AccountLoginSource, AccountRecord};
use crate::error::{SamError, SamResult};
use crate::security::SecretString;
use serde::{Deserialize, Serialize};

/// Canonical header columns for TSV and DOCX tabular account exports.
pub const TRANSFER_COLUMNS: &[&str] = &[
    "username",
    "user_id",
    "display_name",
    "alias",
    "group",
    "login_source",
    "password",
    "cookie",
    "totp_secret",
    "robux_balance",
    "saved_place_id",
    "saved_job_id",
    "description",
];

/// Supported file formats for portable account export and import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountTransferFormat {
    /// Tab-Separated Values (`.tsv`).
    Tsv,
    /// OpenXML Word document table (`.docx`).
    Docx,
    /// Structured SAM JSON archive (`.json`).
    Json,
    /// Deflate-compressed ZIP bundle containing JSON + TSV (`.zip`).
    Zip,
    /// GZIP-compressed POSIX TAR archive containing JSON (`.tar.gz`).
    TarGz,
    /// Zstandard-compressed JSON stream (`.zstd`).
    Zstd,
}

impl AccountTransferFormat {
    /// Parses a format identifier or extension string (e.g. `"tsv"`, `".tar.gz"`, `"zstd"`).
    pub fn parse(raw: &str) -> SamResult<Self> {
        let norm = raw.trim().trim_start_matches('.').to_ascii_lowercase();
        match norm.as_str() {
            "tsv" => Ok(Self::Tsv),
            "docx" => Ok(Self::Docx),
            "json" => Ok(Self::Json),
            "zip" => Ok(Self::Zip),
            "tar.gz" | "tar_gz" | "targz" | "tgz" => Ok(Self::TarGz),
            "zstd" | "zst" => Ok(Self::Zstd),
            _ => Err(SamError::invalid_input(format!(
                "Unsupported account transfer format '{raw}'"
            ))),
        }
    }

    /// Returns the canonical filename extension without leading dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Tsv => "tsv",
            Self::Docx => "docx",
            Self::Json => "json",
            Self::Zip => "zip",
            Self::TarGz => "tar.gz",
            Self::Zstd => "zstd",
        }
    }
}

/// Serializable flat projection of a single `AccountRecord` for multi-format export/import.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortableAccountRow {
    /// Roblox account username.
    #[serde(default)]
    pub username: String,
    /// Numeric Roblox user ID.
    #[serde(default)]
    pub user_id: Option<u64>,
    /// Public display name.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Optional user alias.
    #[serde(default)]
    pub alias: String,
    /// Account group name.
    #[serde(default)]
    pub group: String,
    /// Original login source (`user_pass`, `cookie`, `quick_login`, `browser_interactive`).
    #[serde(default)]
    pub login_source: String,
    /// Optional plaintext password when explicitly opted in.
    #[serde(default)]
    pub password: String,
    /// Optional `.ROBLOSECURITY` cookie when explicitly opted in.
    #[serde(default)]
    pub cookie: String,
    /// Optional Base32 TOTP secret.
    #[serde(default)]
    pub totp_secret: String,
    /// Last known Robux balance.
    #[serde(default)]
    pub robux_balance: Option<u64>,
    /// Optional saved default Place ID.
    #[serde(default)]
    pub saved_place_id: Option<u64>,
    /// Optional saved Job ID.
    #[serde(default)]
    pub saved_job_id: Option<String>,
    /// Freeform account description/note.
    #[serde(default)]
    pub description: String,
    /// Optional Base64 PKCS#8 HBA private key (exported strictly when `include_cookies` is enabled).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hba_private_key: String,
    /// Optional non-secret companion session cookies (exported strictly when `include_cookies` is enabled).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companion_cookies: Vec<String>,
}

impl PortableAccountRow {
    /// Converts a vault [`AccountRecord`] into a portable transfer row.
    pub fn from_record(
        rec: &AccountRecord,
        include_passwords: bool,
        include_cookies: bool,
    ) -> Self {
        let login_source = match rec.login_source {
            AccountLoginSource::UserPass => "user_pass",
            AccountLoginSource::Cookie => "cookie",
            AccountLoginSource::QuickLogin => "quick_login",
            AccountLoginSource::BrowserInteractive => "browser_interactive",
        };
        let password = if include_passwords
            && rec.login_source == AccountLoginSource::UserPass
        {
            rec.password
                .as_ref()
                .map(|p| p.expose_secret().to_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let cookie = if include_cookies {
            rec.security_token
                .as_ref()
                .map(|c| c.expose_secret().to_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let totp_secret = if include_passwords {
            rec.totp_secret
                .as_ref()
                .map(|t| t.expose_secret().to_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };

        let hba_private_key = if include_cookies {
            rec.hba_private_key_pkcs8.as_ref().map(|k| k.expose_secret().to_owned()).unwrap_or_default()
        } else { String::new() };
        let companion_cookies = if include_cookies { rec.companion_cookies.clone() } else { Vec::new() };

        Self {
            username: rec.username.clone(),
            user_id: rec.user_id,
            display_name: rec.display_name.clone(),
            alias: rec.alias.clone(),
            group: rec.group.clone(),
            login_source: login_source.to_owned(),
            password,
            cookie,
            totp_secret,
            robux_balance: rec.robux_balance,
            saved_place_id: rec.saved_place_id,
            saved_job_id: rec.saved_job_id.clone(),
            description: rec.description.clone(),
            hba_private_key,
            companion_cookies,
        }
    }

    /// Converts this portable row back into a live [`AccountRecord`].
    pub fn into_account_record(self) -> Option<AccountRecord> {
        let uname = self.username.trim().to_owned();
        if uname.is_empty() && self.cookie.trim().is_empty() {
            return None;
        }
        let source = match self.login_source.trim().to_ascii_lowercase().as_str() {
            "user_pass" | "password" => AccountLoginSource::UserPass,
            "quick_login" => AccountLoginSource::QuickLogin,
            "browser_interactive" | "browser" => AccountLoginSource::BrowserInteractive,
            "cookie" => AccountLoginSource::Cookie,
            _ if !self.password.trim().is_empty() => AccountLoginSource::UserPass,
            _ => AccountLoginSource::Cookie,
        };
        let mut rec = AccountRecord::new(uname, source);
        rec.user_id = self.user_id;
        rec.display_name = self.display_name.filter(|s| !s.trim().is_empty());
        rec.alias = self.alias;
        if !self.group.trim().is_empty() {
            rec.group = self.group.trim().to_owned();
        }
        if !self.password.is_empty() {
            rec.password = Some(SecretString::new(self.password));
        }
        if !self.cookie.trim().is_empty() {
            rec.security_token = Some(SecretString::new(self.cookie.trim()));
        }
        if !self.hba_private_key.trim().is_empty() {
            rec.hba_private_key_pkcs8 = Some(SecretString::new(self.hba_private_key.trim()));
        }
        if !self.companion_cookies.is_empty() {
            rec.merge_companion_cookies(&self.companion_cookies);
        }
        if !self.totp_secret.trim().is_empty() {
            rec.totp_secret = Some(SecretString::new(self.totp_secret.trim()));
        }
        rec.robux_balance = self.robux_balance;
        rec.saved_place_id = self.saved_place_id;
        rec.saved_job_id = self.saved_job_id.filter(|s| !s.trim().is_empty());
        rec.description = self.description;
        Some(rec)
    }

    /// Converts this row into ordered string cells aligned with [`TRANSFER_COLUMNS`].
    pub fn to_cells(&self) -> Vec<String> {
        vec![
            self.username.clone(),
            self.user_id.map(|v| v.to_string()).unwrap_or_default(),
            self.display_name.clone().unwrap_or_default(),
            self.alias.clone(),
            self.group.clone(),
            self.login_source.clone(),
            self.password.clone(),
            self.cookie.clone(),
            self.totp_secret.clone(),
            self.robux_balance.map(|v| v.to_string()).unwrap_or_default(),
            self.saved_place_id.map(|v| v.to_string()).unwrap_or_default(),
            self.saved_job_id.clone().unwrap_or_default(),
            self.description.clone(),
        ]
    }

    /// Parses ordered string cells aligned with [`TRANSFER_COLUMNS`].
    pub fn from_cells(cells: &[String]) -> Option<Self> {
        let get = |i: usize| cells.get(i).cloned().unwrap_or_default();
        let row = Self {
            username: get(0),
            user_id: get(1).trim().parse::<u64>().ok(),
            display_name: opt_non_empty(get(2)),
            alias: get(3),
            group: get(4),
            login_source: get(5),
            password: get(6),
            cookie: get(7),
            totp_secret: get(8),
            robux_balance: get(9).trim().parse::<u64>().ok(),
            saved_place_id: get(10).trim().parse::<u64>().ok(),
            saved_job_id: opt_non_empty(get(11)),
            description: get(12),
            hba_private_key: String::new(),
            companion_cookies: Vec::new(),
        };
        if row.username.trim().is_empty() && row.cookie.trim().is_empty() {
            None
        } else {
            Some(row)
        }
    }
}

fn opt_non_empty(s: String) -> Option<String> {
    if s.trim().is_empty() { None } else { Some(s) }
}
