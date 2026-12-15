//! Request and response envelope types for [`crate::roblox_api::pipeline::RobloxHttpPipeline`].
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Add optional hba_private_key field and with_account() builder on PipelineRequest for unified x-bound-auth-token and companion cookie propagation.
//! - 1.0.2 (2026-12-14): Add optional extra_cookies on PipelineRequest and response_cookies on PipelineResponse for stateless cross-request session continuity (Quick Login).
//! - 1.0.1 (2026-12-13): Add optional raw_body field for multipart uploads through RobloxHttpPipeline.
//! - 1.0.0 (2026-12-13): Extract PipelineRequest, PipelineResponse, and Set-Cookie extractor from http_pipeline.rs.

use crate::account::AccountRecord;
use crate::region::{ContinueAnywayOnceToken, LoginTouchpoint};
use crate::security::SecretString;
use reqwest::Method;
use std::collections::HashMap;
use uuid::Uuid;

/// Outbound authenticated or anonymous Roblox HTTP request descriptor.
#[derive(Debug, Clone)]
pub struct PipelineRequest {
    /// HTTP verb (`GET`, `POST`, `PATCH`, `DELETE`).
    pub method: Method,
    /// Full target endpoint URL.
    pub url: String,
    /// Optional account UUID driving proxy resolution and CSRF caching.
    pub account_id: Option<Uuid>,
    /// Optional numeric Roblox user ID used during 2FA verification.
    pub user_id: Option<u64>,
    /// Optional `.ROBLOSECURITY` authentication cookie.
    pub security_token: Option<SecretString>,
    /// Optional Base32 TOTP secret or static 6-digit backup code for auto 2FA.
    pub totp_secret: Option<SecretString>,
    /// Optional Base64 PKCS#8 ECDSA P-256 private key for `x-bound-auth-token` signing.
    pub hba_private_key: Option<SecretString>,
    /// Optional JSON payload body.
    pub json_body: Option<serde_json::Value>,
    /// Optional raw binary payload `(content_type, bytes)` for multipart form uploads.
    pub raw_body: Option<(String, Vec<u8>)>,
    /// Optional extra request headers (`Content-Type`, `Referer`, etc.).
    pub extra_headers: Vec<(String, String)>,
    /// Optional extra `name=value` cookie pairs sent alongside `.ROBLOSECURITY`.
    pub extra_cookies: Vec<String>,
    /// When set, enforces [`crate::region::RegionLoginGate`] check before dispatching the request.
    pub login_touchpoint: Option<LoginTouchpoint>,
    /// Optional single-use override token minted after user clicked `Continue Anyway`.
    pub vietnam_override: Option<ContinueAnywayOnceToken>,
}

impl PipelineRequest {
    /// Creates a minimal request targeting `method` and `url`.
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            account_id: None,
            user_id: None,
            security_token: None,
            totp_secret: None,
            hba_private_key: None,
            json_body: None,
            raw_body: None,
            extra_headers: Vec::new(),
            extra_cookies: Vec::new(),
            login_touchpoint: None,
            vietnam_override: None,
        }
    }

    /// Populates account ID, user ID, `.ROBLOSECURITY`, TOTP, HBA private key, and companion cookies from `account`.
    pub fn with_account(mut self, account: &AccountRecord) -> Self {
        self.account_id = Some(account.account_id);
        self.user_id = account.user_id;
        self.security_token = account.security_token.clone();
        self.totp_secret = account.totp_secret.clone();
        self.hba_private_key = account.hba_private_key_pkcs8.clone();
        for c in &account.companion_cookies {
            if !self.extra_cookies.iter().any(|existing| existing == c) {
                self.extra_cookies.push(c.clone());
            }
        }
        self
    }
}

/// Completed response produced by [`crate::roblox_api::pipeline::RobloxHttpPipeline::execute`].
#[derive(Debug, Clone)]
pub struct PipelineResponse {
    /// HTTP status code.
    pub status: u16,
    /// Lowercased response header map (single values).
    pub headers: HashMap<String, String>,
    /// UTF-8 response body text.
    pub body: String,
    /// Newly rotated `.ROBLOSECURITY` cookie if returned via `Set-Cookie`.
    pub rotated_security_token: Option<SecretString>,
    /// Non-secret `name=value` session cookies returned via `Set-Cookie` (excludes `.ROBLOSECURITY`).
    pub response_cookies: Vec<String>,
    /// Proxy ID used to execute this request (`None` when Direct).
    pub resolved_proxy_id: Option<String>,
}

/// Extracts non-secret `name=value` cookie pairs from `Set-Cookie` headers (excluding `.ROBLOSECURITY`).
pub(crate) fn extract_non_secret_cookies(headers: &reqwest::header::HeaderMap) -> Vec<String> {
    let mut out = Vec::new();
    for value in headers.get_all(reqwest::header::SET_COOKIE) {
        let Ok(raw) = value.to_str() else { continue };
        let first_pair = raw.split(';').next().unwrap_or(raw).trim();
        if first_pair.is_empty()
            || first_pair.starts_with(".ROBLOSECURITY=")
            || !first_pair.contains('=')
        {
            continue;
        }
        out.push(first_pair.to_owned());
    }
    out
}

/// Extracts a freshly rotated `.ROBLOSECURITY` cookie from HTTP `Set-Cookie` headers.
pub(crate) fn extract_rotated_roblosecurity(
    headers: &reqwest::header::HeaderMap,
) -> Option<SecretString> {
    for value in headers.get_all(reqwest::header::SET_COOKIE) {
        let Ok(raw) = value.to_str() else { continue };
        let first_pair = raw.split(';').next().unwrap_or(raw).trim();
        if let Some(token) = first_pair.strip_prefix(".ROBLOSECURITY=")
            && token.len() > 12
        {
            return Some(SecretString::new(token));
        }
    }
    None
}
