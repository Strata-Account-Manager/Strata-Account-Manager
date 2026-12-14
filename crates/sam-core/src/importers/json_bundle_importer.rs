//! Importer for external JSON account (`accounts.json`) and proxy (`proxies.json`) databases.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Delegate proxies.json parsing to dedicated json_proxy_parser module.
//! - 1.0.0 (2026-12-13): Initial ExternalJsonBundleImporter mapping accounts, proxy profiles, pools, and assignments.

use crate::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use crate::error::{SamError, SamResult};
use crate::importers::ExternalJsonImportBundle;
use crate::importers::json_proxy_parser::parse_external_proxies;
use crate::security::SecretString;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ExternalAccountsRoot {
    Array(Vec<ExternalAccountJson>),
    Wrapped { accounts: Vec<ExternalAccountJson> },
}

#[derive(Debug, Deserialize)]
struct ExternalAccountJson {
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    alias: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    totp_secret: Option<String>,
    #[serde(default)]
    cookie: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    user_id: Option<u64>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    robux_balance: Option<u64>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    last_checked: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
}

/// Importer for external JSON account and proxy databases (`accounts.json` and `proxies.json`).
pub struct ExternalJsonBundleImporter;

impl ExternalJsonBundleImporter {
    /// Imports external JSON accounts and optional `proxies.json` into an [`ExternalJsonImportBundle`].
    pub fn import(
        accounts_json: Option<&str>,
        proxies_json: Option<&str>,
    ) -> SamResult<ExternalJsonImportBundle> {
        let mut warnings = Vec::new();
        let accounts = match accounts_json {
            Some(raw) => parse_external_accounts(raw, &mut warnings)?,
            None => Vec::new(),
        };

        let (proxies, pools, assignments, default_proxy_id) = match proxies_json {
            Some(raw) => parse_external_proxies(raw, &mut warnings)?,
            None => (Vec::new(), Vec::new(), Vec::new(), None),
        };

        Ok(ExternalJsonImportBundle {
            accounts,
            proxies,
            pools,
            assignments,
            default_proxy_id,
            warnings,
        })
    }
}

fn parse_external_accounts(raw: &str, warnings: &mut Vec<String>) -> SamResult<Vec<AccountRecord>> {
    let root: ExternalAccountsRoot = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|err| SamError::legacy_import(format!("Failed to parse accounts.json: {err}")))?;
    let items = match root {
        ExternalAccountsRoot::Array(list) => list,
        ExternalAccountsRoot::Wrapped { accounts } => accounts,
    };

    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let has_username = item.username.as_deref().is_some_and(|u| !u.is_empty());
        let source = if !has_username && item.cookie.as_deref().is_some_and(|c| !c.is_empty()) {
            AccountLoginSource::Cookie
        } else {
            AccountLoginSource::UserPass
        };

        let mut rec = AccountRecord::new(item.username.unwrap_or_default(), source);
        rec.sort_order = idx as i32;
        if let Some(raw_id) = item.account_id {
            match Uuid::parse_str(raw_id.trim()) {
                Ok(parsed_uuid) => rec.account_id = parsed_uuid,
                Err(_) => warnings.push(format!(
                    "Generated fresh UUID for imported account '{}' with non-UUID id",
                    rec.username
                )),
            }
        }
        rec.alias = item.alias.unwrap_or_default();
        rec.description = item.note.unwrap_or_default();
        rec.user_id = item.user_id;
        rec.display_name = item.display_name;
        rec.robux_balance = item.robux_balance;
        rec.password = item.password.filter(|s| !s.is_empty()).map(SecretString::new);
        rec.totp_secret = item.totp_secret.filter(|s| !s.is_empty()).map(SecretString::new);
        rec.security_token = item.cookie.filter(|s| !s.is_empty()).map(SecretString::new);
        rec.status = map_external_status(item.status.as_deref());
        rec.status_detail = item.detail.unwrap_or_default();
        rec.last_checked_utc = item.last_checked.as_deref().and_then(parse_iso_datetime);
        if let Some(created) = item.created_at.as_deref().and_then(parse_iso_datetime) {
            rec.created_at_utc = created;
        }
        out.push(rec);
    }
    Ok(out)
}

fn map_external_status(raw: Option<&str>) -> AccountHealthStatus {
    match raw.unwrap_or("pending").trim().to_ascii_lowercase().as_str() {
        "valid" => AccountHealthStatus::Valid,
        "checking" => AccountHealthStatus::Checking,
        "invalid_credentials" => AccountHealthStatus::InvalidCredentials,
        "captcha_required" => AccountHealthStatus::CaptchaRequired,
        "security_check" => AccountHealthStatus::SecurityCheck,
        "banned_permanent" => AccountHealthStatus::BannedPermanent,
        "banned_temporary" => AccountHealthStatus::BannedTemporary,
        "rate_limited" => AccountHealthStatus::RateLimited,
        "error" => AccountHealthStatus::Error,
        _ => AccountHealthStatus::Pending,
    }
}

fn parse_iso_datetime(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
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
    fn imports_external_accounts_and_proxies_schema_v1() -> Result<(), Box<dyn std::error::Error>> {
        let accounts_fixture = r#"[
          {
            "account_id": "275c4b43-5a89-4ec2-af90-51155f3f6550",
            "alias": "Farmer01",
            "username": "sample_user",
            "password": "SamplePassword99",
            "totp_secret": "JBSWY3DPEHPK3PXP",
            "cookie": "_|WARNING:-TEST-SAMPLE",
            "status": "banned_temporary",
            "detail": "1 day warning",
            "user_id": 55443322,
            "display_name": "SampleDisplay",
            "robux_balance": 1250,
            "note": "Hold stock",
            "created_at": "2026-09-09T10:30:00"
          }
        ]"#;

        let proxies_fixture = r#"{
          "schema_version": 1,
          "default_proxy_id": "px-1",
          "proxies": [
            {
              "id": "px-1",
              "name": "SG Residential",
              "proxy_type": "socks5",
              "host": "sg.proxy.example",
              "port": 1080,
              "auth_type": "user_pass",
              "username": "sg_user",
              "password": "sg_secret_password",
              "rotation_mode": "sticky_session",
              "session_id": "sess-01",
              "timeout_conn": 8.0,
              "timeout_read": 12.0
            }
          ],
          "pools": [
            {"id": "pool-1", "name": "SEA Pool", "algorithm": "lowest_latency", "proxy_ids": ["px-1"]}
          ],
          "assignments": [
            {"account_id": "275c4b43-5a89-4ec2-af90-51155f3f6550", "mode": "dedicated", "proxy_id": "px-1"}
          ]
        }"#;

        let bundle = ExternalJsonBundleImporter::import(Some(accounts_fixture), Some(proxies_fixture))?;
        assert_eq!(bundle.accounts.len(), 1);
        let acc = &bundle.accounts[0];
        assert_eq!(
            acc.account_id,
            Uuid::parse_str("275c4b43-5a89-4ec2-af90-51155f3f6550")?
        );
        assert_eq!(acc.status, AccountHealthStatus::BannedTemporary);
        assert_eq!(acc.robux_balance, Some(1250));
        assert_eq!(acc.description, "Hold stock");
        assert_eq!(
            acc.totp_secret.as_ref().map(SecretString::expose_secret),
            Some("JBSWY3DPEHPK3PXP")
        );

        assert_eq!(bundle.proxies.len(), 1);
        assert_eq!(bundle.proxies[0].proxy_type, "socks5");
        assert_eq!(bundle.proxies[0].timeout_conn_ms, 8_000);
        assert_eq!(
            bundle.proxies[0].password.as_ref().map(SecretString::expose_secret),
            Some("sg_secret_password")
        );
        assert_eq!(bundle.pools.len(), 1);
        assert_eq!(bundle.assignments.len(), 1);
        assert_eq!(bundle.default_proxy_id.as_deref(), Some("px-1"));
        Ok(())
    }
}
