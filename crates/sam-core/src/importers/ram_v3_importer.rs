//! Importer for legacy `AccountData.json` across Password, DPAPI, and Plain JSON modes.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-13): Remove internal task, rule, and bug-tracking tags from doc comments.
//! - 1.0.1 (2026-12-13): Extract games JSON and INI parsers into `ram_v3_ini_games.rs`.
//! - 1.0.0 (2026-12-13): Initial LegacyRamJsonAndIniImporter mapping legacy fields, games, and INI settings.

use crate::account::{
    AccountHealthStatus, AccountLoginSource, AccountRecord, SavedWindowRect,
    generate_browser_tracker_id,
};
use crate::error::{SamError, SamResult};
use crate::importers::{
    LegacyRamGameEntry, LegacyRamPasswordDecryptor, ParsedLegacyIni, RAM_V3_DPAPI_ENTROPY,
    import_ram_games_json, parse_ram_ini,
};
use crate::security::SecretString;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Platform-injected Windows DPAPI unprotect callback accepting `(ciphertext, shared_entropy)`.
pub type DpapiUnprotectFn<'a> = &'a dyn Fn(&[u8], &[u8]) -> SamResult<Vec<u8>>;

/// Detected storage encoding of a legacy `RAM v3.7.2` `AccountData.json` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyRamAccountDataMode {
    /// Plain UTF-8 JSON (`NoEncryption.IUnderstandTheRisks.iautamor`).
    PlainJson,
    /// Password-encrypted blob with 64-byte `RAMHeader`.
    PasswordEncrypted,
    /// Windows DPAPI encrypted blob using the 56-byte shared entropy.
    WindowsDpapi,
}

/// Complete import output from a legacy `RAM v3.7.2` `AccountData.json` payload.
#[derive(Debug, Clone)]
pub struct RamV3ImportResult {
    /// Detected encryption mode of the source file.
    pub detected_mode: LegacyRamAccountDataMode,
    /// Converted `SAM` account records preserving all metadata and custom fields.
    pub accounts: Vec<AccountRecord>,
    /// Non-fatal import warnings.
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyRamAccountJson {
    #[serde(default)]
    valid: bool,
    #[serde(default)]
    security_token: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    last_use: Option<String>,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default, alias = "UserID")]
    user_id: Option<i64>,
    #[serde(default)]
    fields: BTreeMap<String, String>,
    #[serde(default)]
    last_attempted_refresh: Option<String>,
    #[serde(default, alias = "BrowserTrackerID")]
    browser_tracker_id: Option<String>,
}

/// Importer for legacy Roblox Account Manager v3 vaults, game lists, settings INI, and theme INI.
pub struct LegacyRamJsonAndIniImporter;

impl LegacyRamJsonAndIniImporter {
    /// Detects which of the three `RAM v3.7.2` modes produced `raw_bytes`.
    pub fn detect_mode(raw_bytes: &[u8]) -> LegacyRamAccountDataMode {
        if LegacyRamPasswordDecryptor::is_password_encrypted(raw_bytes) {
            return LegacyRamAccountDataMode::PasswordEncrypted;
        }
        let stripped = raw_bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw_bytes);
        if let Some(&first_non_ws) = stripped.iter().find(|b| !b.is_ascii_whitespace())
            && (first_non_ws == b'[' || first_non_ws == b'{')
        {
            return LegacyRamAccountDataMode::PlainJson;
        }
        LegacyRamAccountDataMode::WindowsDpapi
    }

    /// Imports `AccountData.json` across Password, DPAPI-callback, and Plain JSON modes.
    pub fn import_account_data(
        raw_bytes: &[u8],
        master_password: Option<&SecretString>,
        dpapi_unprotect: Option<DpapiUnprotectFn<'_>>,
    ) -> SamResult<RamV3ImportResult> {
        let mode = Self::detect_mode(raw_bytes);
        let json_bytes = match mode {
            LegacyRamAccountDataMode::PlainJson => {
                raw_bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw_bytes).to_vec()
            }
            LegacyRamAccountDataMode::PasswordEncrypted => {
                let password = master_password.ok_or_else(|| {
                    SamError::legacy_import("Master password is required for encrypted RAM v3 AccountData.json")
                })?;
                LegacyRamPasswordDecryptor::decrypt(raw_bytes, password)?.to_vec()
            }
            LegacyRamAccountDataMode::WindowsDpapi => {
                let unprotect = dpapi_unprotect.ok_or_else(|| {
                    SamError::legacy_import("Windows DPAPI unprotect handler is required on this platform")
                })?;
                unprotect(raw_bytes, RAM_V3_DPAPI_ENTROPY)?
            }
        };

        let raw_accounts: Vec<LegacyRamAccountJson> = serde_json::from_slice(&json_bytes)
            .map_err(|err| SamError::legacy_import(format!("Failed to parse RAM AccountData JSON: {err}")))?;

        let mut accounts = Vec::with_capacity(raw_accounts.len());
        let mut warnings = Vec::new();
        for (idx, item) in raw_accounts.into_iter().enumerate() {
            accounts.push(convert_ram_account(item, idx as i32, &mut warnings));
        }

        Ok(RamV3ImportResult {
            detected_mode: mode,
            accounts,
            warnings,
        })
    }

    /// Imports `RecentGames.json` or `FavoriteGames.json`.
    pub fn import_games_json(raw_json: &str) -> SamResult<Vec<LegacyRamGameEntry>> {
        import_ram_games_json(raw_json)
    }

    /// Parses `RAMSettings.ini` or `RAMTheme.ini`, trimming stray leading whitespace on keys.
    pub fn parse_ini(raw_ini: &str) -> ParsedLegacyIni {
        parse_ram_ini(raw_ini)
    }
}

fn convert_ram_account(
    item: LegacyRamAccountJson,
    sort_order: i32,
    warnings: &mut Vec<String>,
) -> AccountRecord {
    let username = item.username.unwrap_or_default();
    let has_cookie = item.security_token.as_deref().is_some_and(|s| !s.is_empty());
    let source = if has_cookie {
        AccountLoginSource::Cookie
    } else {
        AccountLoginSource::UserPass
    };

    let mut rec = AccountRecord::new(username, source);
    rec.sort_order = sort_order;
    rec.user_id = item.user_id.and_then(|id| (id > 0).then_some(id as u64));
    rec.alias = item.alias.unwrap_or_default();
    rec.description = item.description.unwrap_or_default();
    rec.group = item
        .group
        .filter(|g| !g.trim().is_empty())
        .unwrap_or_else(|| "Default".to_owned());
    rec.password = item.password.filter(|p| !p.is_empty()).map(SecretString::new);
    rec.security_token = item.security_token.filter(|t| !t.is_empty()).map(SecretString::new);
    rec.status = if item.valid {
        AccountHealthStatus::Valid
    } else {
        AccountHealthStatus::InvalidCredentials
    };
    rec.browser_tracker_id = item
        .browser_tracker_id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(generate_browser_tracker_id);
    rec.last_used_utc = item.last_use.as_deref().and_then(parse_dotnet_datetime);
    rec.last_refresh_attempt_utc = item
        .last_attempted_refresh
        .as_deref()
        .and_then(parse_dotnet_datetime);

    extract_special_ram_fields(item.fields, &mut rec, warnings);
    rec
}

fn extract_special_ram_fields(
    mut fields: BTreeMap<String, String>,
    rec: &mut AccountRecord,
    warnings: &mut Vec<String>,
) {
    if let Some(place_raw) = fields.remove("SavedPlaceId") {
        match place_raw.trim().parse::<u64>() {
            Ok(id) if id > 0 => rec.saved_place_id = Some(id),
            _ => warnings.push(format!(
                "Ignored non-numeric SavedPlaceId for imported account '{}'",
                rec.username
            )),
        }
    }
    if let Some(job_raw) = fields.remove("SavedJobId")
        && !job_raw.trim().is_empty()
    {
        rec.saved_job_id = Some(job_raw);
    }
    if let Some(flag_raw) = fields.remove("NoCookieRefresh") {
        rec.no_cookie_refresh = matches!(
            flag_raw.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes"
        );
    }

    let wx = fields.remove("Window_Position_X").and_then(|v| v.parse::<i32>().ok());
    let wy = fields.remove("Window_Position_Y").and_then(|v| v.parse::<i32>().ok());
    let ww = fields.remove("Window_Width").and_then(|v| v.parse::<u32>().ok());
    let wh = fields.remove("Window_Height").and_then(|v| v.parse::<u32>().ok());
    if let (Some(x), Some(y), Some(width), Some(height)) = (wx, wy, ww, wh)
        && width > 0
        && height > 0
    {
        rec.window_rect = Some(SavedWindowRect { x, y, width, height });
    }

    rec.custom_fields = fields;
}

fn parse_dotnet_datetime(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("0001-01-01") {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }
    NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S"))
        .ok()
        .map(|naive| naive.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_plain_dpapi_games_and_ini_without_dropping_fields()
    -> Result<(), Box<dyn std::error::Error>> {
        let ram_json = r#"[
          {
            "Valid": true,
            "SecurityToken": "_|WARNING:-TEST-TOKEN",
            "Username": "BankMain",
            "LastUse": "2026-11-20T12:00:00Z",
            "Alias": "Vault01",
            "Description": "Primary account",
            "Password": "LegacyPassword!",
            "Group": "007 Bank",
            "UserID": 987654321,
            "BrowserTrackerID": "123456789012",
            "Fields": {
              "SavedPlaceId": "2753915549",
              "SavedJobId": "job-abc-123",
              "NoCookieRefresh": "true",
              "Window_Position_X": "100",
              "Window_Position_Y": "50",
              "Window_Width": "800",
              "Window_Height": "600",
              "CustomTier": "VIP"
            }
          }
        ]"#;

        let plain_res =
            LegacyRamJsonAndIniImporter::import_account_data(ram_json.as_bytes(), None, None)?;
        assert_eq!(plain_res.detected_mode, LegacyRamAccountDataMode::PlainJson);
        assert_eq!(plain_res.accounts.len(), 1);
        let acc = &plain_res.accounts[0];
        assert_eq!(acc.username, "BankMain");
        assert_eq!(acc.user_id, Some(987_654_321));
        assert_eq!(acc.browser_tracker_id, "123456789012");
        assert_eq!(acc.saved_place_id, Some(2_753_915_549));
        assert_eq!(acc.saved_job_id.as_deref(), Some("job-abc-123"));
        assert!(acc.no_cookie_refresh);
        assert_eq!(
            acc.window_rect,
            Some(SavedWindowRect { x: 100, y: 50, width: 800, height: 600 })
        );
        assert_eq!(acc.custom_fields.get("CustomTier").map(String::as_str), Some("VIP"));
        assert!(!acc.custom_fields.contains_key("SavedPlaceId"));

        let dpapi_blob = b"\x01\x00\x00\x00FAKE_DPAPI_PAYLOAD";
        let dpapi_res = LegacyRamJsonAndIniImporter::import_account_data(
            dpapi_blob,
            None,
            Some(&|_blob, entropy| {
                assert_eq!(entropy, RAM_V3_DPAPI_ENTROPY);
                Ok(ram_json.as_bytes().to_vec())
            }),
        )?;
        assert_eq!(dpapi_res.detected_mode, LegacyRamAccountDataMode::WindowsDpapi);
        assert_eq!(dpapi_res.accounts.len(), 1);

        let ini = LegacyRamJsonAndIniImporter::parse_ini(
            "[Watcher]\n ExitIfNoConnection = true\n[Theme]\nBackground = #101116\n",
        );
        assert_eq!(
            ini.sections
                .get("Watcher")
                .and_then(|s| s.get("ExitIfNoConnection"))
                .map(String::as_str),
            Some("true")
        );

        let games = LegacyRamJsonAndIniImporter::import_games_json(
            r#"[{"PlaceID": 2753915549, "Name": "Blox Fruits", "PrivateServer": "https://roblox.com/share?code=xyz"}]"#,
        )?;
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].place_id, 2_753_915_549);
        Ok(())
    }
}
