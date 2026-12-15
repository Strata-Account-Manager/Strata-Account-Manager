//! `OpenMultiBrowserTool`: metadata and validation contract for launching isolated authenticated
//! browser sessions across 2 or more live accounts simultaneously.
//!
//! Single-account browser launches live directly on each account card in Accounts Deck;
//! this batch tool strictly enforces `MIN_MULTI_BROWSER_ACCOUNTS = 2`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial OpenMultiBrowserTool metadata and 2+ account selection validator.

use crate::account::AccountRecord;
use crate::tools::{CredentialRequirement, ToolCategory, ToolMetadata};

/// Minimum number of live authenticated accounts required to launch Multi-Browser.
pub const MIN_MULTI_BROWSER_ACCOUNTS: usize = 2;

/// Static metadata for `OpenMultiBrowserTool` (the 26th built-in tool).
pub const OPEN_MULTI_BROWSER_META: ToolMetadata = ToolMetadata {
    id: "open_multi_browser",
    name: "Open Multi-Browser (2+)",
    description: "Opens isolated pre-authenticated browser sessions for 2 or more live accounts simultaneously (cascaded windows on Desktop, sequential guided queue on Mobile).",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Validates that at least [`MIN_MULTI_BROWSER_ACCOUNTS`] live accounts were supplied.
pub fn validate_multi_browser_targets(accounts: &[AccountRecord]) -> Result<usize, String> {
    let live_count = accounts.iter().filter(|a| a.is_authenticated_live()).count();
    if live_count < MIN_MULTI_BROWSER_ACCOUNTS {
        return Err(format!(
            "Open Multi-Browser requires at least {MIN_MULTI_BROWSER_ACCOUNTS} live authenticated accounts (found {live_count}). To open a single account, use Open Browser directly on its card in Accounts Deck."
        ));
    }
    Ok(live_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{AccountHealthStatus, AccountLoginSource};
    use crate::security::SecretString;

    fn live_acc(name: &str) -> AccountRecord {
        let mut r = AccountRecord::new(name, AccountLoginSource::QuickLogin);
        r.status = AccountHealthStatus::Valid;
        r.security_token = Some(SecretString::new("cookie-live-12345678901234567890"));
        r
    }

    #[test]
    fn rejects_single_account_and_accepts_two_or_more_live_accounts() {
        assert!(validate_multi_browser_targets(&[live_acc("a1")]).is_err());
        assert_eq!(
            validate_multi_browser_targets(&[live_acc("a1"), live_acc("a2")]).ok(),
            Some(2)
        );
    }
}
