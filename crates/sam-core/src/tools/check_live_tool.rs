//! `CheckLiveTool`: verifies account health and moderation status via `SessionAuthenticator`.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Persist account health status (e.g. InvalidCredentials) even when auto-relogin fails due to VietnamLoginGuard or network errors so expired sessions never remain falsely Valid.
//! - 1.0.0 (2026-12-13): Initial CheckLiveTool persisting refreshed cookies and ban states atomically.

use crate::account::{AccountHealthStatus, AccountRecord};
use crate::region::{ContinueAnywayOnceToken, RegionLoginGate};
use crate::roblox_api::auth::SessionAuthenticator;
use crate::roblox_api::pipeline::RobloxHttpPipeline;
use crate::storage::VaultRepository;
use crate::tools::{CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome};
use serde_json::json;

/// Static metadata for `CheckLiveTool`.
pub const CHECK_LIVE_META: ToolMetadata = ToolMetadata {
    id: "check_live",
    name: "Check Live Status",
    description: "Verifies session validity, detects bans, and optionally re-authenticates expired cookies.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::AnyAccount,
};

/// Verifies account health and writes updated status and refreshed cookies back to the vault.
pub struct CheckLiveTool {
    authenticator: SessionAuthenticator,
    auto_relogin_on_expired: bool,
}

impl CheckLiveTool {
    /// Creates a new `CheckLiveTool` targeting the configured auth and users base URLs.
    pub fn new(
        auth_base_url: impl Into<String>,
        users_base_url: impl Into<String>,
        auto_relogin_on_expired: bool,
    ) -> Self {
        Self {
            authenticator: SessionAuthenticator::new(auth_base_url, users_base_url),
            auto_relogin_on_expired,
        }
    }

    /// Executes the live check on `account` and persists changes to `vault` when provided.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        account: &mut AccountRecord,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> ToolOutcome {
        let report = match self
            .authenticator
            .verify_or_relogin(pipeline, account, self.auto_relogin_on_expired, vn_override)
            .await
        {
            Ok(rep) => rep,
            Err(err) => {
                if let Some(store) = vault {
                    let _ = store.upsert_atomic(account.clone()).await;
                }
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!("Verified account but failed to save vault: {}", err.message()),
            };
        }

        if report.status == AccountHealthStatus::CaptchaRequired {
            return ToolOutcome::InteractiveChallengeRequired {
                reason: report.detail,
                fallback_url: Some("https://www.roblox.com/login".to_owned()),
            };
        }

        ToolOutcome::Success {
            summary: format!("Status {:?}: {}", report.status, report.detail),
            data: Some(json!({
                "status": report.status,
                "user_id": account.user_id,
                "username": account.username,
            })),
        }
    }
}
