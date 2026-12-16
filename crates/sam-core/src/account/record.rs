//! Canonical encrypted-at-rest `AccountRecord` domain model.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-16): Add backward-compatible `preferred_android_package` field for per-account Android OS-native package / profile routing.
//! - 1.0.3 (2026-12-15): Add backward-compatible HBA P-256 private key, companion session cookies, session IP country, and cookie_updated_utc fields with merge helpers.
//! - 1.0.2 (2026-12-14): Add AccountRecord::is_authenticated_live() and require_authenticated_live() to block tools and game launches on failed, unverified, or cookie-less accounts.
//! - 1.0.1 (2026-12-13): Remove internal task and cross-project parity references from doc comments.
//! - 1.0.0 (2026-12-13): Initial AccountRecord with zeroized secrets, tracker IDs, and cookie aging calculation.

use crate::account::{AccountGroupOrder, AccountHealthStatus, AccountLoginSource, CookieAgingStage, SavedWindowRect};
use crate::error::{SamError, SamResult};
use crate::security::{SecretString, vault_secret_serde};
use chrono::{DateTime, Utc};
use rand::Rng;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Maximum permitted character length for account aliases.
pub const MAX_ALIAS_CHARS: usize = 50;

/// Maximum permitted character length for account notes/descriptions.
pub const MAX_DESCRIPTION_CHARS: usize = 5_000;

/// Canonical encrypted-at-rest account record stored inside `vault.samv`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRecord {
    /// Persistent UUID unique to this account across sessions.
    pub account_id: Uuid,
    /// Optional numeric Roblox User ID.
    pub user_id: Option<u64>,
    /// Roblox username (may be empty initially for raw cookie imports before check).
    pub username: String,
    /// Optional Roblox display name.
    pub display_name: Option<String>,
    /// Optional short user-defined alias (up to 50 chars).
    pub alias: String,
    /// Free-form account note or description (up to 5000 chars).
    pub description: String,
    /// Group label supporting optional numeric sort prefix (e.g., `"007 Bank"`).
    pub group: String,
    /// Explicit manual drag-and-drop sort index.
    pub sort_order: i32,
    /// Origin authentication mechanism used to create or sign into this account.
    pub login_source: AccountLoginSource,
    /// Optional stored password (zeroized in memory, persisted only inside encrypted vault).
    #[serde(default, with = "vault_secret_serde")]
    pub password: Option<SecretString>,
    /// Optional `.ROBLOSECURITY` authentication cookie (zeroized in memory).
    #[serde(default, with = "vault_secret_serde")]
    pub security_token: Option<SecretString>,
    /// Optional Base32 TOTP secret or static 6-digit backup code (zeroized in memory).
    #[serde(default, with = "vault_secret_serde")]
    pub totp_secret: Option<SecretString>,
    /// Optional Base64 PKCS#8 ECDSA P-256 private key for Roblox HBA `x-bound-auth-token` signing.
    #[serde(default, with = "vault_secret_serde")]
    pub hba_private_key_pkcs8: Option<SecretString>,
    /// Non-secret companion Roblox cookies (`RBXEventTrackerV2`, `RBXSessionTracker`, `GuestData`, `.RBXIDCHECK`).
    #[serde(default)]
    pub companion_cookies: Vec<String>,
    /// Two-letter ISO country code observed when this session cookie was issued or verified (used by VPN-Jump Guard for unbound raw cookies).
    #[serde(default)]
    pub session_ip_country: Option<String>,
    /// Latest verified account health status.
    pub status: AccountHealthStatus,
    /// Last redacted diagnostic detail message.
    pub status_detail: String,
    /// Cached Robux balance.
    pub robux_balance: Option<u64>,
    /// Cached pending Robux balance.
    pub pending_robux: Option<u64>,
    /// Masked email returned by Roblox account settings.
    pub email_masked: Option<String>,
    /// Whether the account email is verified.
    pub email_verified: Option<bool>,
    /// Persistent 12-digit BrowserTrackerID used to prevent duplicate game launches.
    pub browser_tracker_id: String,
    /// Optional per-account PlaceId override.
    pub saved_place_id: Option<u64>,
    /// Optional per-account JobId or VIP link override.
    pub saved_job_id: Option<String>,
    /// Optional per-account launcher/channel override (`Official`, `Bloxstrap`, `Fishstrap`, `Sober`).
    pub preferred_channel: Option<String>,
    /// Optional per-account Android Roblox package override (`com.roblox.client`, `com.roblox.client.vnggames`, or `__CHOOSER__`).
    #[serde(default)]
    pub preferred_android_package: Option<String>,
    /// Opt-out flag preventing automatic >20-day cookie refresh.
    pub no_cookie_refresh: bool,
    /// Saved window position and dimensions for multi-instance layout restoration.
    pub window_rect: Option<SavedWindowRect>,
    /// Arbitrary user-defined key/value metadata fields.
    pub custom_fields: BTreeMap<String, String>,
    /// Record creation timestamp in UTC.
    pub created_at_utc: DateTime<Utc>,
    /// Timestamp of last active authentication or game launch (drives aging indicator).
    pub last_used_utc: Option<DateTime<Utc>>,
    /// Timestamp of last health or balance check.
    pub last_checked_utc: Option<DateTime<Utc>>,
    /// Timestamp of last automatic cookie refresh attempt.
    pub last_refresh_attempt_utc: Option<DateTime<Utc>>,
    /// Timestamp when `.ROBLOSECURITY` (and optional HBA key) was last issued, rotated, or captured.
    #[serde(default)]
    pub cookie_updated_utc: Option<DateTime<Utc>>,
}

impl AccountRecord {
    /// Creates a new account record populated with a fresh UUID and 12-digit `browser_tracker_id`.
    pub fn new(username: impl Into<String>, login_source: AccountLoginSource) -> Self {
        Self {
            account_id: Uuid::new_v4(),
            user_id: None,
            username: username.into(),
            display_name: None,
            alias: String::new(),
            description: String::new(),
            group: "Default".to_owned(),
            sort_order: 0,
            login_source,
            password: None,
            security_token: None,
            totp_secret: None,
            hba_private_key_pkcs8: None,
            companion_cookies: Vec::new(),
            session_ip_country: None,
            status: AccountHealthStatus::Pending,
            status_detail: String::new(),
            robux_balance: None,
            pending_robux: None,
            email_masked: None,
            email_verified: None,
            browser_tracker_id: generate_browser_tracker_id(),
            saved_place_id: None,
            saved_job_id: None,
            preferred_channel: None,
            preferred_android_package: None,
            no_cookie_refresh: false,
            window_rect: None,
            custom_fields: BTreeMap::new(),
            created_at_utc: Utc::now(),
            last_used_utc: None,
            last_checked_utc: None,
            last_refresh_attempt_utc: None,
            cookie_updated_utc: None,
        }
    }

    /// Returns `true` when this account carries an encrypted ECDSA P-256 HBA private key.
    pub fn has_hba_key(&self) -> bool {
        self.hba_private_key_pkcs8
            .as_ref()
            .is_some_and(|k| !k.expose_secret().trim().is_empty())
    }

    /// Merges non-secret Roblox companion cookies (`name=value`), replacing older entries with the same name.
    pub fn merge_companion_cookies(&mut self, incoming: &[String]) {
        const ALLOWED: &[&str] = &[
            "rbxeventtrackerv2",
            "rbxsessiontracker",
            "guestdata",
            ".rbxidcheck",
            "rbx-ip2",
        ];
        for raw in incoming {
            let pair = raw.split(';').next().unwrap_or(raw).trim();
            let Some((name, val)) = pair.split_once('=') else { continue };
            let name_lower = name.trim().to_ascii_lowercase();
            if val.trim().is_empty() || !ALLOWED.contains(&name_lower.as_str()) {
                continue;
            }
            self.companion_cookies.retain(|existing| {
                existing
                    .split('=')
                    .next()
                    .is_none_or(|n| !n.trim().eq_ignore_ascii_case(name.trim()))
            });
            self.companion_cookies.push(format!("{}={}", name.trim(), val.trim()));
        }
    }

    /// Records a newly issued, captured, or rotated `.ROBLOSECURITY` cookie and updates activity timestamps.
    pub fn apply_fresh_cookie(
        &mut self,
        cookie: SecretString,
        hba_key: Option<SecretString>,
        companion: &[String],
        ip_country: Option<String>,
    ) {
        let now = Utc::now();
        self.security_token = Some(cookie);
        if let Some(key) = hba_key {
            self.hba_private_key_pkcs8 = Some(key);
        }
        if !companion.is_empty() {
            self.merge_companion_cookies(companion);
        }
        if let Some(cc) = ip_country.filter(|c| !c.trim().is_empty()) {
            self.session_ip_country = Some(cc.trim().to_ascii_uppercase());
        }
        self.cookie_updated_utc = Some(now);
        self.last_used_utc = Some(now);
        self.last_checked_utc = Some(now);
    }

    /// Returns `true` ONLY when this account is verified `Valid` AND holds a non-empty `.ROBLOSECURITY` cookie.
    pub fn is_authenticated_live(&self) -> bool {
        self.status == AccountHealthStatus::Valid
            && self
                .security_token
                .as_ref()
                .is_some_and(|t| !t.expose_secret().trim().is_empty())
    }

    /// Enforces that this account has completed sign-in with a live cookie before allowing `action_name`.
    pub fn require_authenticated_live(&self, action_name: &str) -> SamResult<()> {
        if self.is_authenticated_live() {
            return Ok(());
        }
        let label = if !self.username.trim().is_empty() {
            format!("@{}", self.username)
        } else {
            format!("Account {}", &self.account_id.to_string()[..8])
        };
        let has_cookie = self
            .security_token
            .as_ref()
            .is_some_and(|t| !t.expose_secret().trim().is_empty());
        let reason = if !has_cookie {
            format!("missing valid .ROBLOSECURITY cookie (status: {:?})", self.status)
        } else {
            format!("account session is not healthy (status: {:?})", self.status)
        };
        Err(SamError::invalid_input(format!(
            "{action_name} is blocked for {label}: {reason}. Sign in successfully and obtain a valid cookie first."
        )))
    }

    /// Parses this account's group into its sortable [`AccountGroupOrder`].
    pub fn group_order(&self) -> AccountGroupOrder {
        AccountGroupOrder::parse(&self.group)
    }

    /// Computes the cookie aging stage relative to `now_utc` using configurable day thresholds.
    pub fn cookie_aging_stage(
        &self,
        now_utc: DateTime<Utc>,
        warn_days: u64,
        critical_days: u64,
    ) -> CookieAgingStage {
        let reference = self.last_used_utc.unwrap_or(self.created_at_utc);
        let elapsed_secs = (now_utc - reference).num_seconds().max(0) as u64;
        let days = elapsed_secs / 86_400;

        let safe_warn = warn_days.max(1);
        let safe_critical = critical_days.max(safe_warn + 1);

        if days < safe_warn {
            CookieAgingStage::Fresh { days }
        } else if days >= safe_critical {
            CookieAgingStage::Critical { days }
        } else {
            let span = (safe_critical - safe_warn) as f32;
            let progress = (days - safe_warn) as f32;
            CookieAgingStage::Warning {
                days,
                severity_ratio: (progress / span).clamp(0.0, 1.0),
            }
        }
    }
}

/// Generates a random 12-digit numeric BrowserTrackerID (first digit `1..=9`).
pub fn generate_browser_tracker_id() -> String {
    let mut rng = OsRng;
    let first: u8 = rng.gen_range(1..=9);
    let mut out = String::with_capacity(12);
    out.push(char::from(b'0' + first));
    for _ in 0..11 {
        let digit: u8 = rng.gen_range(0..=9);
        out.push(char::from(b'0' + digit));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn computes_cookie_aging_thresholds_from_fresh_to_critical() {
        let now = Utc::now();
        let mut account = AccountRecord::new("aging_tester", AccountLoginSource::Cookie);
        assert_eq!(account.browser_tracker_id.len(), 12);
        assert!(account.browser_tracker_id.bytes().all(|b| b.is_ascii_digit()));

        account.last_used_utc = Some(now - Duration::days(10));
        assert_eq!(
            account.cookie_aging_stage(now, 20, 60),
            CookieAgingStage::Fresh { days: 10 }
        );

        account.last_used_utc = Some(now - Duration::days(40));
        match account.cookie_aging_stage(now, 20, 60) {
            CookieAgingStage::Warning {
                days,
                severity_ratio,
            } => {
                assert_eq!(days, 40);
                assert!((severity_ratio - 0.5).abs() < 0.01);
            }
            other => panic!("Expected Warning stage, got {other:?}"),
        }

        account.last_used_utc = Some(now - Duration::days(65));
        assert_eq!(
            account.cookie_aging_stage(now, 20, 60),
            CookieAgingStage::Critical { days: 65 }
        );

        // Unauthenticated / error / missing-cookie accounts must be strictly rejected.
        assert!(!account.is_authenticated_live());
        assert!(account.require_authenticated_live("Join Game").is_err());
        account.security_token = Some(SecretString::new("_|WARNING:-DO-NOT-SHARE-THIS.|_LIVE"));
        account.status = AccountHealthStatus::CaptchaRequired;
        assert!(!account.is_authenticated_live());
        account.status = AccountHealthStatus::Valid;
        assert!(account.is_authenticated_live());
        assert!(account.require_authenticated_live("Join Game").is_ok());
    }
}
