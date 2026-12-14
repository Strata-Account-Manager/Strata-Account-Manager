//! `ReadMailTool`: fetches masked email address and verification status from Roblox.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Format output and clipboard payload as `username:mail` for clean multi-account Copy All export.
//! - 1.0.0 (2026-12-13): Initial ReadMailTool querying accountsettings/v1/email and updating VaultRepository.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `ReadMailTool`.
pub const READ_MAIL_META: ToolMetadata = ToolMetadata {
    id: "read_mail",
    name: "Read Email Status",
    description: "Fetches the account's masked email address and verification flag.",
    category: ToolCategory::AccountSecurity,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct EmailStatusResponse {
    #[serde(rename = "emailAddress", default)]
    email_address: Option<String>,
    #[serde(default)]
    verified: bool,
}

/// Reads the masked email and verification state for an authenticated account.
pub struct ReadMailTool {
    accountsettings_base_url: String,
}

impl ReadMailTool {
    /// Creates a new `ReadMailTool` targeting `accountsettings_base_url`.
    pub fn new(accountsettings_base_url: impl Into<String>) -> Self {
        Self {
            accountsettings_base_url: accountsettings_base_url
                .into()
                .trim_end_matches('/')
                .to_owned(),
        }
    }

    /// Queries `GET /v1/email` and updates `email_masked` and `email_verified` in `vault`.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
    ) -> ToolOutcome {
        if let Err(popup) = enforce_credential_requirement(&READ_MAIL_META, account, audit_logger) {
            return ToolOutcome::WarningPopup(popup);
        }

        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/email", self.accountsettings_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();

        let resp = match pipeline.execute(&req).await {
            Ok(r) => r,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        if resp.status != 200 {
            return ToolOutcome::Failed {
                reason: format!("Email lookup returned HTTP {}", resp.status),
            };
        }

        let parsed: EmailStatusResponse = match serde_json::from_str(&resp.body) {
            Ok(p) => p,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: format!("Invalid email status JSON: {err}"),
                };
            }
        };

        account.email_masked = parsed.email_address.clone();
        account.email_verified = Some(parsed.verified);

        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!("Read email but failed saving vault: {}", err.message()),
            };
        }

        let mail_display = parsed
            .email_address
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("None");
        let user_mail_line = format!("{}:{mail_display}", account.username);
        let verified_badge = if parsed.verified {
            "Verified"
        } else {
            "Unverified"
        };

        ToolOutcome::Success {
            summary: format!("{user_mail_line} ({verified_badge})"),
            data: Some(json!({
                "username": account.username,
                "email_masked": parsed.email_address,
                "verified": parsed.verified,
                "clipboard_text": user_mail_line,
            })),
        }
    }
}
