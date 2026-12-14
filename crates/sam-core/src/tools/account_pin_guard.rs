//! `AccountPinGuard`: inspects and unlocks 4-digit Roblox account PINs before security changes.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial AccountPinGuard supporting status query and PIN unlock.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Snapshot of an account's 4-digit Roblox PIN lock state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountPinStatus {
    /// True if a 4-digit account PIN is enabled on this account.
    #[serde(rename = "isEnabled", default)]
    pub is_enabled: bool,
    /// Optional remaining seconds the PIN stays unlocked.
    #[serde(rename = "unlockedUntil", default)]
    pub unlocked_until: Option<u64>,
}

/// Checks and unlocks Roblox account PINs via [`RobloxHttpPipeline`].
pub struct AccountPinGuard {
    auth_base_url: String,
}

impl AccountPinGuard {
    /// Creates a new PIN guard targeting `auth_base_url`.
    pub fn new(auth_base_url: impl Into<String>) -> Self {
        Self {
            auth_base_url: auth_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Queries `GET /v1/account/pin` to determine whether the account PIN is enabled/locked.
    pub async fn fetch_status<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
    ) -> SamResult<AccountPinStatus> {
        let cookie = account.security_token.clone().ok_or_else(|| {
            SamError::invalid_input("Active session cookie is required to check account PIN status")
        })?;
        let mut req = PipelineRequest::new(Method::GET, format!("{}/v1/account/pin", self.auth_base_url));
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = Some(cookie);

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Account PIN status query failed with HTTP {}",
                resp.status
            )));
        }
        serde_json::from_str(&resp.body)
            .map_err(|err| SamError::roblox_api(format!("Invalid account PIN JSON: {err}")))
    }

    /// Unlocks the account PIN using `pin` (4 ASCII digits) via `POST /v1/account/pin/unlock`.
    pub async fn unlock<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        pin: &SecretString,
    ) -> SamResult<bool> {
        let raw_pin = pin.expose_secret().trim();
        if raw_pin.len() != 4 || !raw_pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(SamError::invalid_input(
                "Account PIN must be exactly 4 numeric digits",
            ));
        }
        let cookie = account.security_token.clone().ok_or_else(|| {
            SamError::invalid_input("Active session cookie is required to unlock account PIN")
        })?;

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/account/pin/unlock", self.auth_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = Some(cookie);
        req.totp_secret = account.totp_secret.clone();
        req.json_body = Some(json!({ "pin": raw_pin }));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Account PIN unlock rejected with HTTP {}",
                resp.status
            )));
        }
        Ok(true)
    }
}
