//! `CopyFullCredentialsTool`: exports `username:pass:totp:cookies` strictly for `UserPass` accounts.
//!
//! Always preserves all 4 colon-delimited columns (`username:pass::cookie` when no TOTP secret
//! is stored) so passwords containing `:` round-trip cleanly into `AccountInputParser`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial CopyFullCredentialsTool enforcing UserPass login-source warning popup and 4-column export format.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::security::SecretString;
use crate::tools::{
    CredentialRequirement, SensitiveClipboardExport, ToolCategory, ToolMetadata, ToolWarningPopup,
    account_display_label, enforce_credential_requirement,
};

/// Static metadata for `CopyFullCredentialsTool`.
pub const COPY_FULL_CREDENTIALS_META: ToolMetadata = ToolMetadata {
    id: "copy_full_credentials",
    name: "Copy Full Credentials (user:pass:totp:cookie)",
    description: "Copies username:password:totp:cookie (1 account per line) strictly for accounts signed in with username and password.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresUserPassPassword,
};

/// Exports `username:password:totp:cookie` (or `username:password::cookie`) for `UserPass` accounts.
pub struct CopyFullCredentialsTool;

impl CopyFullCredentialsTool {
    /// Extracts the 4-column credential+cookie line if the account uses `UserPass` with a saved
    /// password and valid cookie; otherwise logs `WARN` and returns [`ToolWarningPopup`].
    pub fn execute(
        account: &AccountRecord,
        audit_logger: Option<&StructuredAuditLogger>,
    ) -> Result<SensitiveClipboardExport, ToolWarningPopup> {
        enforce_credential_requirement(&COPY_FULL_CREDENTIALS_META, account, audit_logger)?;

        let Some(password) = account.password.as_ref().filter(|p| !p.is_empty()) else {
            return Err(ToolWarningPopup {
                title: "Copy Full Credentials Requires Password Login".to_owned(),
                message: "No saved password is available for this account.".to_owned(),
                tool_id: COPY_FULL_CREDENTIALS_META.id.to_owned(),
                account_id: account.account_id,
                account_label: account_display_label(account),
                actual_login_source: account.login_source,
            });
        };

        let Some(cookie) = account
            .security_token
            .as_ref()
            .filter(|c| !c.expose_secret().trim().is_empty())
        else {
            return Err(ToolWarningPopup {
                title: "Cookie Not Available".to_owned(),
                message: format!(
                    "Account '{}' does not have an active .ROBLOSECURITY cookie yet.",
                    account_display_label(account)
                ),
                tool_id: COPY_FULL_CREDENTIALS_META.id.to_owned(),
                account_id: account.account_id,
                account_label: account_display_label(account),
                actual_login_source: account.login_source,
            });
        };

        let totp = account
            .totp_secret
            .as_ref()
            .map(SecretString::expose_secret)
            .map(str::trim)
            .unwrap_or("");
        let formatted = format!(
            "{}:{}:{}:{}",
            account.username.trim(),
            password.expose_secret(),
            totp,
            cookie.expose_secret().trim()
        );

        Ok(SensitiveClipboardExport {
            value: SecretString::new(formatted),
            summary: format!("Prepared full credentials for '{}'", account_display_label(account)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;

    #[test]
    fn formats_four_columns_with_and_without_totp_and_rejects_cookie_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut cookie_only = AccountRecord::new("ck_only", AccountLoginSource::Cookie);
        cookie_only.security_token = Some(SecretString::new("_|WARNING:-DO-NOT-SHARE-THIS.|_TOK1"));
        assert!(CopyFullCredentialsTool::execute(&cookie_only, None).is_err());

        let mut no_totp = AccountRecord::new("alice", AccountLoginSource::UserPass);
        no_totp.password = Some(SecretString::new("Pa:ss!123"));
        no_totp.security_token = Some(SecretString::new("_|WARNING:-DO-NOT-SHARE-THIS.|_TOK2"));
        let res1 = CopyFullCredentialsTool::execute(&no_totp, None).map_err(|p| p.message)?;
        assert_eq!(
            res1.value.expose_secret(),
            "alice:Pa:ss!123::_|WARNING:-DO-NOT-SHARE-THIS.|_TOK2"
        );

        let mut with_totp = AccountRecord::new("bob", AccountLoginSource::UserPass);
        with_totp.password = Some(SecretString::new("Pass!456"));
        with_totp.totp_secret = Some(SecretString::new("JBSWY3DPEHPK3PXP"));
        with_totp.security_token = Some(SecretString::new("_|WARNING:-DO-NOT-SHARE-THIS.|_TOK3"));
        let res2 = CopyFullCredentialsTool::execute(&with_totp, None).map_err(|p| p.message)?;
        assert_eq!(
            res2.value.expose_secret(),
            "bob:Pass!456:JBSWY3DPEHPK3PXP:_|WARNING:-DO-NOT-SHARE-THIS.|_TOK3"
        );
        Ok(())
    }
}
