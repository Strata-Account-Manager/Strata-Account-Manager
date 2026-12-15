//! Unified account tool contract, credential-source guard, and structured warning popups.
//!
//! Password-dependent tools (such as Copy Password, Copy Credentials, and Change Password)
//! enforce [`CredentialRequirement::RequiresUserPassPassword`]: when invoked on an account
//! signed in via Cookie, Quick Login, or Browser Interactive, the guard logs an English `WARN`
//! audit record and produces a [`ToolWarningPopup`] so the UI alerts the operator immediately.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Add EmailOneTimeCode and Passkey labels to login_source_english_label.
//! - 1.0.1 (2026-12-14): Add enforce_authenticated_live_account guard blocking all tools on failed, unverified, or cookie-less accounts with WARN log + WarningPopup.
//! - 1.0.0 (2026-12-13): Initial AccountTool metadata, ToolOutcome, CredentialRequirement, and warning popup guard.

use crate::account::{AccountLoginSource, AccountRecord};
use crate::diagnostics::{AuditLevel, StructuredAuditLogger};
use crate::security::SecretString;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Functional grouping displayed in the Tools Studio view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    /// Health checks, Robux balances, and credential/cookie export utilities.
    InspectionAndExport,
    /// Email, password, birthday, display name, 2FA, PIN, and session management.
    AccountSecurity,
    /// Follow privacy, friend requests, blocking, avatars, and outfits.
    SocialAndAvatar,
    /// Creator games, publishing, game passes, and paid experience purchases.
    CreatorAndEconomy,
}

/// Authentication precondition enforced before executing an account tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialRequirement {
    /// Tool can run on any account record regardless of login source.
    AnyAccount,
    /// Tool requires an active `.ROBLOSECURITY` session cookie.
    RequiresCookie,
    /// Tool strictly requires an account logged in via Username + Password with a saved password.
    RequiresUserPassPassword,
}

/// Static descriptor registered in [`crate::tools::ToolRegistry`] for each tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolMetadata {
    /// Stable snake_case identifier (e.g., `"copy_password"`, `"create_gamepass"`).
    pub id: &'static str,
    /// English display title shown in the UI.
    pub name: &'static str,
    /// Concise English description of what the tool does.
    pub description: &'static str,
    /// UI category grouping.
    pub category: ToolCategory,
    /// Whether this tool can execute across multiple accounts in [`crate::tools::BatchToolRunner`].
    pub supports_batch: bool,
    /// Credential precondition checked prior to execution.
    pub credential_requirement: CredentialRequirement,
}

/// Structured English warning modal payload emitted when a credential precondition is not met.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolWarningPopup {
    /// Modal dialog title in English.
    pub title: String,
    /// Detailed English explanation displayed inside the warning modal.
    pub message: String,
    /// Tool identifier that triggered the warning.
    pub tool_id: String,
    /// Affected account UUID.
    pub account_id: Uuid,
    /// Safe display identity (`username` or short account UUID).
    pub account_label: String,
    /// Actual login source of the account (`cookie`, `quick_login`, `browser_interactive`, `user_pass`).
    pub actual_login_source: AccountLoginSource,
}

/// Structured result produced by executing any account tool on a single account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolOutcome {
    /// Operation completed successfully with safe display summary and optional structured payload.
    Success {
        /// English summary safe for logs and UI tables.
        summary: String,
        /// Optional structured JSON result data (never contains unredacted secrets unless explicitly copied).
        data: Option<serde_json::Value>,
    },
    /// Operation was blocked with a structured English `WARN` log and warning popup payload.
    WarningPopup(ToolWarningPopup),
    /// Operation paused awaiting manual user resolution of CAPTCHA, Passkey, or Email/SMS 2FA.
    InteractiveChallengeRequired {
        /// English explanation shown to the user.
        reason: String,
        /// Optional external browser fallback URL.
        fallback_url: Option<String>,
    },
    /// Operation failed with a redacted English diagnostic reason.
    Failed {
        /// Redacted English error message.
        reason: String,
    },
    /// Operation was cancelled via cooperative cancellation token.
    Cancelled,
}

impl ToolOutcome {
    /// Returns true if the outcome is [`ToolOutcome::Success`].
    pub const fn is_success(&self) -> bool {
        matches!(self, Self::Success { .. })
    }

    /// Returns true if the outcome is [`ToolOutcome::WarningPopup`].
    pub const fn is_warning_popup(&self) -> bool {
        matches!(self, Self::WarningPopup(_))
    }
}

/// Blocks execution of any tool when `account` has not completed sign-in (`status != Valid` or missing cookie),
/// logging an English `WARN` audit record and returning a [`ToolWarningPopup`].
pub fn enforce_authenticated_live_account(
    tool_id: &str,
    tool_name: &str,
    account: &AccountRecord,
    audit_logger: Option<&StructuredAuditLogger>,
) -> Result<(), ToolWarningPopup> {
    if account.is_authenticated_live() {
        return Ok(());
    }
    let label = account_display_label(account);
    let has_cookie = account
        .security_token
        .as_ref()
        .is_some_and(|t| !t.expose_secret().trim().is_empty());
    let reason = if !has_cookie {
        format!("has no valid .ROBLOSECURITY cookie (status: {:?})", account.status)
    } else {
        format!("is not in a valid logged-in state (status: {:?})", account.status)
    };
    let message = format!(
        "{tool_name} is disabled for '{label}' because this account {reason}. Complete sign-in and obtain a live cookie first."
    );
    log_tool_warning(audit_logger, tool_id, account.account_id, &message);
    Err(ToolWarningPopup {
        title: "Account Not Logged In".to_owned(),
        message,
        tool_id: tool_id.to_owned(),
        account_id: account.account_id,
        account_label: label,
        actual_login_source: account.login_source,
    })
}

/// Evaluates [`CredentialRequirement`] against `account`, emitting an English `WARN` audit log
/// and returning [`ToolWarningPopup`] whenever a password-dependent tool is invoked on a
/// Cookie, Quick Login, or Browser Interactive account (or an account lacking a saved password).
pub fn enforce_credential_requirement(
    meta: &ToolMetadata,
    account: &AccountRecord,
    audit_logger: Option<&StructuredAuditLogger>,
) -> Result<(), ToolWarningPopup> {
    let label = account_display_label(account);

    match meta.credential_requirement {
        CredentialRequirement::AnyAccount => Ok(()),
        CredentialRequirement::RequiresCookie => {
            if account.security_token.as_ref().is_some_and(|t| !t.is_empty()) {
                Ok(())
            } else {
                let message = format!(
                    "{} requires an active .ROBLOSECURITY cookie, but account '{}' has no saved session cookie.",
                    meta.name, label
                );
                log_tool_warning(audit_logger, meta.id, account.account_id, &message);
                Err(ToolWarningPopup {
                    title: format!("{} Unavailable", meta.name),
                    message,
                    tool_id: meta.id.to_owned(),
                    account_id: account.account_id,
                    account_label: label,
                    actual_login_source: account.login_source,
                })
            }
        }
        CredentialRequirement::RequiresUserPassPassword => {
            let has_password = account.password.as_ref().is_some_and(|p| !p.is_empty());
            if account.login_source == AccountLoginSource::UserPass && has_password {
                Ok(())
            } else {
                let source_label = login_source_english_label(account.login_source);
                let message = if account.login_source != AccountLoginSource::UserPass {
                    format!(
                        "{} is only available for accounts signed in with a username and password. Account '{}' was added via {} and does not support password actions.",
                        meta.name, label, source_label
                    )
                } else {
                    format!(
                        "{} requires a saved password, but account '{}' has no password stored in the vault.",
                        meta.name, label
                    )
                };
                log_tool_warning(audit_logger, meta.id, account.account_id, &message);
                Err(ToolWarningPopup {
                    title: format!("{} Requires Password Login", meta.name),
                    message,
                    tool_id: meta.id.to_owned(),
                    account_id: account.account_id,
                    account_label: label,
                    actual_login_source: account.login_source,
                })
            }
        }
    }
}

/// Returns a redacted, human-friendly identifier for `account`.
pub fn account_display_label(account: &AccountRecord) -> String {
    if !account.username.trim().is_empty() {
        account.username.clone()
    } else if !account.alias.trim().is_empty() {
        account.alias.clone()
    } else {
        let short_id = account.account_id.to_string();
        format!("Account {}", &short_id[..8])
    }
}

/// Returns the standardized English display label for an [`AccountLoginSource`].
pub const fn login_source_english_label(source: AccountLoginSource) -> &'static str {
    match source {
        AccountLoginSource::UserPass => "Username & Password",
        AccountLoginSource::EmailOneTimeCode => "Email One-Time Code",
        AccountLoginSource::Passkey => "Passkey",
        AccountLoginSource::Cookie => "Cookie",
        AccountLoginSource::QuickLogin => "Quick Login",
        AccountLoginSource::BrowserInteractive => "Browser Login",
    }
}

/// Helper for returning a copied sensitive string without logging its contents.
#[derive(Debug, Clone)]
pub struct SensitiveClipboardExport {
    /// Zeroized text intended strictly for clipboard copy or user export dialog.
    pub value: SecretString,
    /// Safe English confirmation summary for the audit log and UI toast.
    pub summary: String,
}

fn log_tool_warning(
    audit_logger: Option<&StructuredAuditLogger>,
    tool_id: &str,
    account_id: Uuid,
    message: &str,
) {
    if let Some(logger) = audit_logger {
        let _ = logger.log(
            AuditLevel::Warn,
            format!("tool.{tool_id}"),
            message,
            Some(account_id.to_string()),
        );
    }
}
