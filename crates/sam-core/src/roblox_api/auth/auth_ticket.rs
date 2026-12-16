//! Roblox `authentication-ticket` client for native client game launches.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Include Origin: https://www.roblox.com alongside Referer for reliable auth-ticket minting.
//! - 1.0.1 (2026-12-14): Enforce AccountRecord::require_authenticated_live before requesting a Roblox launch AuthTicket.
//! - 1.0.0 (2026-12-13): Initial AuthTicketClient requesting single-use rbx-authentication-ticket headers.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use reqwest::Method;

/// Requests single-use Roblox client launch authentication tickets via [`RobloxHttpPipeline`].
pub struct AuthTicketClient {
    auth_base_url: String,
}

impl AuthTicketClient {
    /// Creates a new client targeting `auth_base_url` (default `https://auth.roblox.com`).
    pub fn new(auth_base_url: impl Into<String>) -> Self {
        Self {
            auth_base_url: auth_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Requests a single-use `rbx-authentication-ticket` for `account`.
    pub async fn request_ticket<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
    ) -> SamResult<SecretString> {
        account.require_authenticated_live("Join Game")?;
        let cookie = account.security_token.clone().ok_or_else(|| {
            SamError::invalid_input("Account requires a valid .ROBLOSECURITY cookie to launch")
        })?;

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/authentication-ticket", self.auth_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = Some(cookie);
        req.totp_secret = account.totp_secret.clone();
        req.extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/".to_owned()));
        req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        req.json_body = Some(serde_json::json!({}));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Authentication ticket request failed with HTTP {}",
                resp.status
            )));
        }

        let ticket = resp
            .headers
            .get("rbx-authentication-ticket")
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| {
                SamError::roblox_api("Response did not include rbx-authentication-ticket header")
            })?;

        Ok(SecretString::new(ticket.as_str()))
    }
}
