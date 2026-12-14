//! Credential copy tools enforcing password login-source validation with `WARN + Popup`.
//!
//! `CopyPasswordTool` and `CopyCredentialsTool` ONLY operate on accounts signed in via
//! `AccountLoginSource::UserPass` with a stored password. When invoked on Cookie, Quick Login,
//! or Browser Interactive accounts, they emit an English `WARN` audit log and return a
//! [`ToolWarningPopup`] rather than copying empty text.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial CopyPasswordTool, CopyCredentialsTool, and CopyUsernameTool with strict login-source warning popups.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::security::SecretString;
use crate::tools::{
    CredentialRequirement, SensitiveClipboardExport, ToolCategory, ToolMetadata, ToolWarningPopup,
    enforce_credential_requirement,
};

/// Static metadata for `CopyPasswordTool`.
pub const COPY_PASSWORD_META: ToolMetadata = ToolMetadata {
    id: "copy_password",
    name: "Copy Password",
    description: "Copies the saved password for accounts signed in with username and password.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresUserPassPassword,
};

/// Static metadata for `CopyCredentialsTool`.
pub const COPY_CREDENTIALS_META: ToolMetadata = ToolMetadata {
    id: "copy_credentials",
    name: "Copy Credentials (user:pass[:totp])",
    description: "Copies username:password[:totp] for accounts signed in with username and password.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresUserPassPassword,
};

/// Static metadata for `CopyUsernameTool`.
pub const COPY_USERNAME_META: ToolMetadata = ToolMetadata {
    id: "copy_username",
    name: "Copy Username",
    description: "Copies the account username to clipboard.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::AnyAccount,
};

/// Copies the stored password of a `UserPass` account, returning a warning popup otherwise.
pub struct CopyPasswordTool;

impl CopyPasswordTool {
    /// Extracts the zeroized password if the account uses `UserPass` with a saved password;
    /// otherwise logs a `WARN` entry and returns [`ToolWarningPopup`].
    pub fn execute(
        account: &AccountRecord,
        audit_logger: Option<&StructuredAuditLogger>,
    ) -> Result<SensitiveClipboardExport, ToolWarningPopup> {
        enforce_credential_requirement(&COPY_PASSWORD_META, account, audit_logger)?;
        let Some(password) = account.password.as_ref() else {
            return Err(ToolWarningPopup {
                title: "Copy Password Requires Password Login".to_owned(),
                message: "No saved password is available for this account.".to_owned(),
                tool_id: COPY_PASSWORD_META.id.to_owned(),
                account_id: account.account_id,
                account_label: crate::tools::account_display_label(account),
                actual_login_source: account.login_source,
            });
        };

        Ok(SensitiveClipboardExport {
            value: password.clone(),
            summary: format!("Prepared password for '{}'", account.username),
        })
    }
}

/// Copies `username:password` (or `username:password:totp_secret`) for `UserPass` accounts.
pub struct CopyCredentialsTool;

impl CopyCredentialsTool {
    /// Extracts `user:pass[:totp]` if the account uses `UserPass` with a saved password;
    /// otherwise logs a `WARN` entry and returns [`ToolWarningPopup`].
    pub fn execute(
        account: &AccountRecord,
        audit_logger: Option<&StructuredAuditLogger>,
    ) -> Result<SensitiveClipboardExport, ToolWarningPopup> {
        enforce_credential_requirement(&COPY_CREDENTIALS_META, account, audit_logger)?;
        let Some(password) = account.password.as_ref() else {
            return Err(ToolWarningPopup {
                title: "Copy Credentials Requires Password Login".to_owned(),
                message: "No saved password is available for this account.".to_owned(),
                tool_id: COPY_CREDENTIALS_META.id.to_owned(),
                account_id: account.account_id,
                account_label: crate::tools::account_display_label(account),
                actual_login_source: account.login_source,
            });
        };

        let formatted = match &account.totp_secret {
            Some(totp) if !totp.is_empty() => format!(
                "{}:{}:{}",
                account.username,
                password.expose_secret(),
                totp.expose_secret()
            ),
            _ => format!("{}:{}", account.username, password.expose_secret()),
        };

        Ok(SensitiveClipboardExport {
            value: SecretString::new(formatted),
            summary: format!("Prepared credentials for '{}'", account.username),
        })
    }
}

/// Copies the account's username.
pub struct CopyUsernameTool;

impl CopyUsernameTool {
    /// Returns the account username or an English warning popup if the username is not yet resolved.
    pub fn execute(account: &AccountRecord) -> Result<String, ToolWarningPopup> {
        if account.username.trim().is_empty() {
            return Err(ToolWarningPopup {
                title: "Username Not Available".to_owned(),
                message: "This account does not have a resolved username yet. Run Check Live first."
                    .to_owned(),
                tool_id: COPY_USERNAME_META.id.to_owned(),
                account_id: account.account_id,
                account_label: crate::tools::account_display_label(account),
                actual_login_source: account.login_source,
            });
        }
        Ok(account.username.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use tempfile::tempdir;

    #[test]
    fn copy_password_warns_with_popup_and_audit_log_for_non_userpass_accounts()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let logger = StructuredAuditLogger::new(dir.path(), 65_536, 2)?;
        let mut rx = logger.subscribe();

        // Cookie, QuickLogin, and BrowserInteractive accounts MUST all emit WARN + WarningPopup.
        for source in [
            AccountLoginSource::Cookie,
            AccountLoginSource::QuickLogin,
            AccountLoginSource::BrowserInteractive,
        ] {
            let mut acc = AccountRecord::new("session_only", source);
            acc.security_token = Some(SecretString::new("cookie_val"));

            let popup = CopyPasswordTool::execute(&acc, Some(&logger))
                .err()
                .ok_or("expected warning popup")?;
            assert_eq!(popup.tool_id, "copy_password");
            assert_eq!(popup.actual_login_source, source);
            assert!(popup.title.contains("Requires Password Login"));

            let log_entry = rx.try_recv()?;
            assert_eq!(log_entry.level, crate::diagnostics::AuditLevel::Warn);
            assert!(log_entry.message.contains("only available for accounts signed in with a username and password"));
        }

        // Valid UserPass account with saved password succeeds cleanly.
        let mut userpass = AccountRecord::new("valid_user", AccountLoginSource::UserPass);
        userpass.password = Some(SecretString::new("MyPass2026!"));
        userpass.totp_secret = Some(SecretString::new("JBSWY3DPEHPK3PXP"));

        let copied_pw = CopyPasswordTool::execute(&userpass, Some(&logger))
            .map_err(|p| p.message)?;
        assert_eq!(copied_pw.value.expose_secret(), "MyPass2026!");

        let copied_creds = CopyCredentialsTool::execute(&userpass, Some(&logger))
            .map_err(|p| p.message)?;
        assert_eq!(
            copied_creds.value.expose_secret(),
            "valid_user:MyPass2026!:JBSWY3DPEHPK3PXP"
        );
        Ok(())
    }
}
