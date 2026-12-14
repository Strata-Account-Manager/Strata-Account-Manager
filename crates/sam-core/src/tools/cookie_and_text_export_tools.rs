//! Cookie retrieval and formatted multi-account export tools (`GetCookiesTool`, `FormattedTextExportTool`).
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Compact CSV/JSON renderers to keep module cleanly under line cap.
//! - 1.0.1 (2026-12-14): Reject dead or banned cookies in GetCookiesTool instead of falsely exporting stale tokens.
//! - 1.0.0 (2026-12-13): Initial GetCookiesTool (with expired cookie re-login) and FormattedTextExportTool (5-line, CSV, JSON).

use crate::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use crate::diagnostics::{AuditLevel, StructuredAuditLogger};
use crate::region::{ContinueAnywayOnceToken, RegionLoginGate};
use crate::roblox_api::auth::SessionAuthenticator;
use crate::roblox_api::pipeline::RobloxHttpPipeline;
use crate::security::SecretString;
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, SensitiveClipboardExport, ToolCategory, ToolMetadata, ToolOutcome,
    ToolWarningPopup, account_display_label, login_source_english_label,
};
use serde::{Deserialize, Serialize};

/// Static metadata for `GetCookiesTool`.
pub const GET_COOKIES_META: ToolMetadata = ToolMetadata {
    id: "get_cookies",
    name: "Get Cookies",
    description: "Exports .ROBLOSECURITY cookies, automatically re-authenticating expired cookies when credentials exist.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::AnyAccount,
};

/// Static metadata for `FormattedTextExportTool`.
pub const FORMATTED_TEXT_EXPORT_META: ToolMetadata = ToolMetadata {
    id: "formatted_text_export",
    name: "Export Accounts (Report / CSV / JSON)",
    description: "Exports account summaries in 5-line report, CSV, or JSON format.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::AnyAccount,
};

/// Cookie output layout selected by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CookieExportFormat {
    /// Raw `.ROBLOSECURITY` token only.
    CookieOnly,
    /// `username:cookie` format.
    UsernameAndCookie,
}

/// Structured report output format for [`FormattedTextExportTool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextExportFormat {
    /// Compact 5-line human-readable account block.
    FiveLineReport,
    /// Comma-separated values with header row.
    Csv,
    /// Pretty-printed JSON array.
    Json,
}

/// Retrieves live `.ROBLOSECURITY` cookies, auto-relogging expired `UserPass` accounts.
pub struct GetCookiesTool {
    authenticator: SessionAuthenticator,
}

impl GetCookiesTool {
    /// Creates a new `GetCookiesTool` targeting the configured auth and users base URLs.
    pub fn new(auth_base_url: impl Into<String>, users_base_url: impl Into<String>) -> Self {
        Self {
            authenticator: SessionAuthenticator::new(auth_base_url, users_base_url),
        }
    }

    /// Ensures `account` has a live cookie (re-logging in if expired and credentials exist)
    /// and formats it according to `format`.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        account: &mut AccountRecord,
        format: CookieExportFormat,
        auto_relogin_on_expired: bool,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> Result<SensitiveClipboardExport, ToolOutcome> {
        let report = self
            .authenticator
            .verify_or_relogin(pipeline, account, auto_relogin_on_expired, vn_override)
            .await
            .map_err(|err| ToolOutcome::Failed {
                reason: err.message().to_owned(),
            })?;

        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return Err(ToolOutcome::Failed {
                reason: format!("Cookie refreshed but failed saving vault: {}", err.message()),
            });
        }

        if report.status != AccountHealthStatus::Valid {
            return Err(ToolOutcome::Failed {
                reason: format!(
                    "Account cookie is not valid ({:?}: {})",
                    report.status, report.detail
                ),
            });
        }

        let Some(cookie) = account.security_token.as_ref().filter(|c| !c.is_empty()) else {
            return Err(ToolOutcome::Failed {
                reason: format!(
                    "No valid cookie available after verification ({:?}: {})",
                    report.status, report.detail
                ),
            });
        };

        let rendered = match format {
            CookieExportFormat::CookieOnly => cookie.expose_secret().to_owned(),
            CookieExportFormat::UsernameAndCookie => {
                format!("{}:{}", account.username, cookie.expose_secret())
            }
        };

        Ok(SensitiveClipboardExport {
            value: SecretString::new(rendered),
            summary: format!("Exported live cookie for '{}'", account_display_label(account)),
        })
    }
}

/// Result produced by [`FormattedTextExportTool::export`].
#[derive(Debug, Clone)]
pub struct TextExportOutput {
    /// Rendered export payload wrapped in [`SecretString`] (may include passwords/cookies if requested).
    pub payload: SecretString,
    /// Per-account warning popups when `include_passwords` was requested for non-UserPass accounts.
    pub warnings: Vec<ToolWarningPopup>,
}

/// Exports multiple accounts into 5-line report, CSV, or JSON text.
pub struct FormattedTextExportTool;

impl FormattedTextExportTool {
    /// Exports `accounts` in `format`. If `include_passwords` is true and any account was not
    /// signed in via `UserPass`, logs a `WARN` entry and records a [`ToolWarningPopup`].
    pub fn export(
        accounts: &[AccountRecord],
        format: TextExportFormat,
        include_passwords: bool,
        include_cookies: bool,
        audit_logger: Option<&StructuredAuditLogger>,
    ) -> TextExportOutput {
        let mut warnings = Vec::new();
        if include_passwords {
            for acc in accounts {
                let has_pw = acc.password.as_ref().is_some_and(|p| !p.is_empty());
                if acc.login_source != AccountLoginSource::UserPass || !has_pw {
                    let label = account_display_label(acc);
                    let msg = format!(
                        "Password export is only available for Username & Password accounts. Account '{}' uses {} so its password field was omitted.",
                        label,
                        login_source_english_label(acc.login_source)
                    );
                    if let Some(logger) = audit_logger {
                        let _ = logger.log(
                            AuditLevel::Warn,
                            "tool.formatted_text_export",
                            &msg,
                            Some(acc.account_id.to_string()),
                        );
                    }
                    warnings.push(ToolWarningPopup {
                        title: "Password Export Warning".to_owned(),
                        message: msg,
                        tool_id: FORMATTED_TEXT_EXPORT_META.id.to_owned(),
                        account_id: acc.account_id,
                        account_label: label,
                        actual_login_source: acc.login_source,
                    });
                }
            }
        }

        let text = match format {
            TextExportFormat::FiveLineReport => {
                render_five_line_report(accounts, include_passwords, include_cookies)
            }
            TextExportFormat::Csv => render_csv(accounts, include_passwords, include_cookies),
            TextExportFormat::Json => render_json(accounts, include_passwords, include_cookies),
        };

        TextExportOutput {
            payload: SecretString::new(text),
            warnings,
        }
    }
}

fn exportable_password(acc: &AccountRecord, include: bool) -> &str {
    if include && acc.login_source == AccountLoginSource::UserPass {
        acc.password.as_ref().map_or("", SecretString::expose_secret)
    } else {
        ""
    }
}

fn render_five_line_report(
    accounts: &[AccountRecord],
    include_passwords: bool,
    include_cookies: bool,
) -> String {
    accounts
        .iter()
        .map(|acc| {
            let pw = exportable_password(acc, include_passwords);
            let ck = if include_cookies {
                acc.security_token
                    .as_ref()
                    .map_or("", SecretString::expose_secret)
            } else {
                ""
            };
            format!(
                "Username: {}\nUserID: {}\nStatus: {:?} | Robux: {}\nPassword: {}\nCookie: {}\nNote: {}",
                acc.username,
                acc.user_id.map_or_else(|| "-".to_owned(), |id| id.to_string()),
                acc.status,
                acc.robux_balance.unwrap_or(0),
                if pw.is_empty() { "-" } else { pw },
                if ck.is_empty() { "-" } else { ck },
                if acc.description.is_empty() { "-" } else { &acc.description }
            )
        })
        .collect::<Vec<_>>()
        .join("\n---\n")
}

fn render_csv(accounts: &[AccountRecord], include_passwords: bool, include_cookies: bool) -> String {
    let mut out = String::from("username,user_id,status,robux,group,password,cookie,note\n");
    for acc in accounts {
        let pw = exportable_password(acc, include_passwords);
        let ck = if include_cookies { acc.security_token.as_ref().map_or("", SecretString::expose_secret) } else { "" };
        out.push_str(&format!(
            "{},{},{:?},{},{},{},{},{}\n",
            csv_escape(&acc.username),
            acc.user_id.map_or_else(String::new, |id| id.to_string()),
            acc.status,
            acc.robux_balance.unwrap_or(0),
            csv_escape(&acc.group),
            csv_escape(pw),
            csv_escape(ck),
            csv_escape(&acc.description)
        ));
    }
    out
}

fn render_json(accounts: &[AccountRecord], include_passwords: bool, include_cookies: bool) -> String {
    let rows: Vec<serde_json::Value> = accounts
        .iter()
        .map(|acc| {
            let mut obj = serde_json::json!({
                "account_id": acc.account_id, "username": acc.username, "user_id": acc.user_id,
                "status": acc.status, "robux_balance": acc.robux_balance, "group": acc.group, "note": acc.description,
            });
            if include_passwords && acc.login_source == AccountLoginSource::UserPass && let Some(pw) = &acc.password {
                obj["password"] = serde_json::Value::String(pw.expose_secret().to_owned());
            }
            if include_cookies && let Some(ck) = &acc.security_token {
                obj["cookie"] = serde_json::Value::String(ck.expose_secret().to_owned());
            }
            obj
        })
        .collect();
    serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_owned())
}

fn csv_escape(val: &str) -> String {
    if val.contains(',') || val.contains('"') || val.contains('\n') {
        format!("\"{}\"", val.replace('"', "\"\""))
    } else {
        val.to_owned()
    }
}
