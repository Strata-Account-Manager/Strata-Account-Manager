//! Multi-account combined export document builder (`.txt` 5-line report, `.csv`, and `.json`)
//! wired to the 5-OS native Save As file picker.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial FormattedExportBundleBuilder producing combined multi-account UTF-8 files with RFC 4180 CSV escaping and password-source guards.

use crate::account::{AccountLoginSource, AccountRecord};
use crate::security::SecretString;
use crate::tools::TextExportFormat;
use chrono::Utc;
use serde_json::{Value, json};

/// Combined multi-account export document ready to save via the OS file picker or copy.
#[derive(Debug, Clone)]
pub struct FormattedExportDocument {
    /// Suggested file name including format extension (e.g., `sam-accounts-20261215.csv`).
    pub default_filename: String,
    /// File extension without leading dot (`txt`, `csv`, or `json`).
    pub extension: &'static str,
    /// Standard MIME type for Android SAF and iOS document export pickers.
    pub mime_type: &'static str,
    /// UTF-8 document bytes wrapped in [`SecretString`] because exports may contain credentials.
    pub content: SecretString,
    /// Total number of accounts included in the document.
    pub account_count: usize,
}

/// Builds a combined multi-account export file in 5-line report, CSV, or JSON format.
pub struct FormattedExportBundleBuilder;

impl FormattedExportBundleBuilder {
    /// Serializes `accounts` into a single export document according to `format`.
    pub fn build(
        accounts: &[AccountRecord],
        format: TextExportFormat,
        include_passwords: bool,
        include_cookies: bool,
    ) -> FormattedExportDocument {
        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        let (extension, mime_type, rendered) = match format {
            TextExportFormat::FiveLineReport => (
                "txt",
                "text/plain",
                render_five_line_report(accounts, include_passwords, include_cookies),
            ),
            TextExportFormat::Csv => (
                "csv",
                "text/csv",
                render_csv(accounts, include_passwords, include_cookies),
            ),
            TextExportFormat::Json => (
                "json",
                "application/json",
                render_json(accounts, include_passwords, include_cookies),
            ),
        };

        FormattedExportDocument {
            default_filename: format!("sam-accounts-{stamp}.{extension}"),
            extension,
            mime_type,
            content: SecretString::new(rendered),
            account_count: accounts.len(),
        }
    }
}

fn export_password(acc: &AccountRecord, include: bool) -> String {
    if include && acc.login_source == AccountLoginSource::UserPass {
        acc.password
            .as_ref()
            .map(|p| p.expose_secret().to_owned())
            .unwrap_or_default()
    } else {
        String::new()
    }
}

fn export_cookie(acc: &AccountRecord, include: bool) -> String {
    if include {
        acc.security_token
            .as_ref()
            .map(|c| c.expose_secret().to_owned())
            .unwrap_or_default()
    } else {
        String::new()
    }
}

fn render_five_line_report(
    accounts: &[AccountRecord],
    include_passwords: bool,
    include_cookies: bool,
) -> String {
    let mut blocks = Vec::with_capacity(accounts.len());
    for acc in accounts {
        let mut lines = vec![
            format!("Username: {}", acc.username),
            format!("User ID: {}", acc.user_id.map(|v| v.to_string()).unwrap_or_else(|| "N/A".to_owned())),
            format!("Method: {} | Status: {:?} | Group: {}", acc.login_source.display_label(), acc.status, acc.group),
            format!("Robux: {} | Email: {}", acc.robux_balance.map(|v| v.to_string()).unwrap_or_else(|| "—".to_owned()), acc.email_masked.as_deref().unwrap_or("—")),
            format!("Note: {}", if acc.description.trim().is_empty() { "—" } else { acc.description.trim() }),
        ];
        let pw = export_password(acc, include_passwords);
        if !pw.is_empty() {
            lines.push(format!("Password: {pw}"));
        }
        let ck = export_cookie(acc, include_cookies);
        if !ck.is_empty() {
            lines.push(format!("Cookie: {ck}"));
        }
        blocks.push(lines.join("\n"));
    }
    blocks.join("\n---\n")
}

fn render_csv(
    accounts: &[AccountRecord],
    include_passwords: bool,
    include_cookies: bool,
) -> String {
    let mut rows = vec![
        "username,user_id,login_method,status,group,robux,email,note,password,cookie".to_owned(),
    ];
    for acc in accounts {
        let cells = [
            acc.username.clone(),
            acc.user_id.map(|v| v.to_string()).unwrap_or_default(),
            acc.login_source.as_str().to_owned(),
            format!("{:?}", acc.status),
            acc.group.clone(),
            acc.robux_balance.map(|v| v.to_string()).unwrap_or_default(),
            acc.email_masked.clone().unwrap_or_default(),
            acc.description.clone(),
            export_password(acc, include_passwords),
            export_cookie(acc, include_cookies),
        ];
        rows.push(
            cells
                .iter()
                .map(|c| csv_escape(c))
                .collect::<Vec<String>>()
                .join(","),
        );
    }
    rows.join("\n")
}

fn render_json(
    accounts: &[AccountRecord],
    include_passwords: bool,
    include_cookies: bool,
) -> String {
    let arr: Vec<Value> = accounts
        .iter()
        .map(|acc| {
            let mut obj = json!({
                "username": acc.username,
                "user_id": acc.user_id,
                "login_source": acc.login_source.as_str(),
                "status": acc.status,
                "group": acc.group,
                "robux_balance": acc.robux_balance,
                "email_masked": acc.email_masked,
                "note": acc.description,
            });
            if include_passwords
                && acc.login_source == AccountLoginSource::UserPass
                && let Some(pw) = acc.password.as_ref()
            {
                obj["password"] = Value::String(pw.expose_secret().to_owned());
            }
            if include_cookies && let Some(ck) = acc.security_token.as_ref() {
                obj["cookie"] = Value::String(ck.expose_secret().to_owned());
            }
            obj
        })
        .collect();
    serde_json::to_string_pretty(&arr).unwrap_or_else(|_| "[]".to_owned())
}

fn csv_escape(raw: &str) -> String {
    if raw.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", raw.replace('"', "\"\""))
    } else {
        raw.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_csv_and_json_bundles_respecting_password_source() {
        let mut a1 = AccountRecord::new("shiroz", AccountLoginSource::UserPass);
        a1.password = Some(SecretString::new("Sec,ret\"1"));
        let mut a2 = AccountRecord::new("ql_acc", AccountLoginSource::QuickLogin);
        a2.password = Some(SecretString::new("should-not-export"));

        let csv_doc =
            FormattedExportBundleBuilder::build(&[a1.clone(), a2.clone()], TextExportFormat::Csv, true, false);
        assert_eq!(csv_doc.extension, "csv");
        let text = csv_doc.content.expose_secret();
        assert!(text.contains("\"Sec,ret\"\"1\""));
        assert!(!text.contains("should-not-export"));

        let json_doc = FormattedExportBundleBuilder::build(&[a1, a2], TextExportFormat::Json, true, false);
        assert_eq!(json_doc.extension, "json");
        assert!(json_doc.content.expose_secret().contains("quick_login"));
    }
}
