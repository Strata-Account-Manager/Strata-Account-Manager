//! Multi-format account line parser (`user:pass`, `user:pass:totp`, `user:pass:totp:cookie`, `user:pass::cookie`, `user:cookie`, raw cookie).
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-15): Add shared sanitize_roblosecurity_cookie helper stripping quotes, Cookie/ROBLOSECURITY headers, trailing attributes, and URL-encoded pipe/hyphen escapes (%7C/%2D/%5F).
//! - 1.0.4 (2026-12-14): Use exact suffix stripping (`::` / `:`) in parse_cookie_line so passwords ending with a literal colon round-trip cleanly.
//! - 1.0.3 (2026-12-14): Support 4-column `username:pass:totp:cookie` and `username:pass::cookie` imports (preserving colons in passwords and restoring UserPass login source).
//! - 1.0.2 (2026-12-13): Check .ROBLOSECURITY= header snippets before raw token matching and strip trailing cookie attributes.
//! - 1.0.1 (2026-12-13): Remove internal task and cross-project tags from doc comments.
//! - 1.0.0 (2026-12-13): Initial AccountInputParser handling colons in passwords, TOTP/6-digit codes, and cookies.

use crate::account::{AccountLoginSource, AccountRecord};
use crate::security::SecretString;
use data_encoding::BASE32_NOPAD;

/// Prefix shared by Roblox `.ROBLOSECURITY` authentication cookies.
pub const ROBLOSECURITY_WARNING_PREFIX: &str = "_|WARNING:-DO-NOT-SHARE-THIS.";

/// Summary returned after parsing multi-line account text.
#[derive(Debug, Clone)]
pub struct ParsedAccountBatch {
    /// Successfully parsed account records.
    pub records: Vec<AccountRecord>,
    /// Line-level warnings for malformed or skipped non-comment rows (1-indexed line numbers).
    pub rejected_lines: Vec<RejectedInputLine>,
}

/// Diagnostic item describing a malformed line rejected by [`AccountInputParser`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedInputLine {
    /// 1-based line number in the source text.
    pub line_number: usize,
    /// Safe English explanation of why the line was rejected (never echoes secrets).
    pub reason: String,
}

/// Stateless parser supporting common multi-line credential and cookie formats.
pub struct AccountInputParser;

impl AccountInputParser {
    /// Parses multi-line input ignoring empty lines and `#` / `//` comments.
    pub fn parse_lines(input: &str) -> ParsedAccountBatch {
        let mut records = Vec::new();
        let mut rejected_lines = Vec::new();

        for (index, raw_line) in input.lines().enumerate() {
            let line_number = index + 1;
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }

            match Self::parse_single_line(trimmed) {
                Ok(record) => records.push(record),
                Err(reason) => rejected_lines.push(RejectedInputLine {
                    line_number,
                    reason,
                }),
            }
        }

        ParsedAccountBatch {
            records,
            rejected_lines,
        }
    }

    fn parse_single_line(line: &str) -> Result<AccountRecord, String> {
        // Case 1: Cookie header snippet `.ROBLOSECURITY=<value>[; Path=/]`.
        if let Some(rest) = strip_cookie_key_prefix(line) {
            let Some(token) = sanitize_roblosecurity_cookie(rest) else {
                return Err("Cookie value after .ROBLOSECURITY= is too short".to_owned());
            };
            let mut record = AccountRecord::new(String::new(), AccountLoginSource::Cookie);
            record.security_token = Some(SecretString::new(token));
            return Ok(record);
        }

        // Case 2: Raw .ROBLOSECURITY cookie or user:cookie / user:pass:cookie (including URL-encoded %7C).
        let decoded_line = decode_cookie_url_escapes(line);
        if let Some(cookie_idx) = decoded_line.find(ROBLOSECURITY_WARNING_PREFIX) {
            return parse_cookie_line(&decoded_line, cookie_idx);
        }

        // Case 3: Delimited `username:password` or `username:password:totp_or_6digit`.
        let Some((username_raw, remainder)) = line.split_once(':') else {
            return Err("Line is neither a .ROBLOSECURITY cookie nor a colon-delimited credential".to_owned());
        };

        let username = username_raw.trim();
        if username.is_empty() {
            return Err("Username before first ':' is empty".to_owned());
        }
        if remainder.is_empty() {
            return Err("Password after first ':' is empty".to_owned());
        }

        let (password, totp_secret) = split_password_and_optional_totp(remainder);
        if password.is_empty() {
            return Err("Password portion is empty".to_owned());
        }

        let mut record = AccountRecord::new(username, AccountLoginSource::UserPass);
        record.password = Some(SecretString::new(password));
        record.totp_secret = totp_secret.map(SecretString::new);
        Ok(record)
    }
}

fn parse_cookie_line(line: &str, cookie_idx: usize) -> Result<AccountRecord, String> {
    let raw_cookie = line[cookie_idx..].trim();
    let Some(cookie) = sanitize_roblosecurity_cookie(raw_cookie) else {
        return Err("Incomplete .ROBLOSECURITY token".to_owned());
    };
    if cookie.len() <= ROBLOSECURITY_WARNING_PREFIX.len() {
        return Err("Incomplete .ROBLOSECURITY token".to_owned());
    }

    let raw_prefix = line[..cookie_idx].trim();
    let has_empty_totp_column = raw_prefix.ends_with("::");
    let prefix = if let Some(stripped) = raw_prefix.strip_suffix("::") {
        stripped.trim()
    } else if let Some(stripped) = raw_prefix.strip_suffix(':') {
        stripped.trim()
    } else {
        raw_prefix
    };
    let mut record = AccountRecord::new(String::new(), AccountLoginSource::Cookie);
    record.security_token = Some(SecretString::new(cookie));

    if !prefix.is_empty() {
        if let Some((user, remainder)) = prefix.split_once(':') {
            let user_trimmed = user.trim();
            if !user_trimmed.is_empty() {
                record.username = user_trimmed.to_owned();
            }
            if !remainder.is_empty() {
                if has_empty_totp_column {
                    record.password = Some(SecretString::new(remainder));
                } else {
                    let (pass, totp) = split_password_and_optional_totp(remainder);
                    if !pass.is_empty() {
                        record.password = Some(SecretString::new(pass));
                    }
                    record.totp_secret = totp.map(SecretString::new);
                }
                if !record.username.is_empty() && record.password.is_some() {
                    record.login_source = AccountLoginSource::UserPass;
                }
            }
        } else {
            record.username = prefix.to_owned();
        }
    }

    Ok(record)
}

/// Cleans a pasted `.ROBLOSECURITY` snippet (handles `Cookie:`, `ROBLOSECURITY=`, quotes, `; Path=/`, and `%7C` URL escapes).
pub fn sanitize_roblosecurity_cookie(raw: &str) -> Option<String> {
    let mut s = raw.trim().trim_matches(|c| c == '"' || c == '\'').trim().to_owned();
    let upper = s.to_ascii_uppercase();
    if let Some(pos) = upper.find(".ROBLOSECURITY=") {
        s = s[pos + ".ROBLOSECURITY=".len()..].to_owned();
    } else if let Some(pos) = upper.find("ROBLOSECURITY=") {
        s = s[pos + "ROBLOSECURITY=".len()..].to_owned();
    }
    let first = s.split(';').next().unwrap_or(&s).trim();
    let unquoted = first.trim_matches(|c| c == '"' || c == '\'').trim();
    let decoded = decode_cookie_url_escapes(unquoted);
    let cleaned = decoded.trim();
    if cleaned.len() < 12 || cleaned.chars().any(char::is_whitespace) {
        return None;
    }
    Some(cleaned.to_owned())
}

fn decode_cookie_url_escapes(input: &str) -> String {
    if !input.contains('%') {
        return input.to_owned();
    }
    input
        .replace("%7C", "|")
        .replace("%7c", "|")
        .replace("%2D", "-")
        .replace("%2d", "-")
        .replace("%5F", "_")
        .replace("%5f", "_")
        .replace("%2E", ".")
        .replace("%2e", ".")
}

fn strip_cookie_key_prefix(line: &str) -> Option<&str> {
    let upper = line.to_ascii_uppercase();
    let needle = ".ROBLOSECURITY=";
    let pos = upper.find(needle)?;
    Some(&line[pos + needle.len()..])
}

/// Splits `password[:totp_or_6digit]` while preserving `:` characters inside complex passwords.
fn split_password_and_optional_totp(remainder: &str) -> (&str, Option<&str>) {
    let Some((left, right)) = remainder.rsplit_once(':') else {
        return (remainder, None);
    };

    let candidate = right.trim();
    if !left.is_empty() && looks_like_totp_or_backup_code(candidate) {
        (left, Some(candidate))
    } else {
        (remainder, None)
    }
}

fn looks_like_totp_or_backup_code(candidate: &str) -> bool {
    let compact: String = candidate
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-')
        .collect();

    if compact.len() == 6 && compact.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }

    // Standard Base32 TOTP secrets are typically >= 16 characters (e.g., 16 or 32 chars).
    let stripped = compact.trim_end_matches('=');
    if stripped.len() < 16 {
        return false;
    }
    let upper = stripped.to_ascii_uppercase();
    upper
        .bytes()
        .all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7'))
        && BASE32_NOPAD.decode(upper.as_bytes()).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fifteen_complex_credential_formats_accurately() {
        let cookie_body = concat!(
            "_|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you",
            "-and-to-steal-your-ROBUX-and-items.|_FAKECOOKIEPAYLOAD123456"
        );
        let input = format!(
            concat!(
                "# Comment line should be ignored\n",
                "// Slash comment should also be ignored\n",
                "\n",
                "alice:simplePass1\n",
                "bob:pass:with:colons@99\n",
                "charlie:P@ss:Word!:JBSWY3DPEHPK3PXP\n",
                "dave:myPass2026:123456\n",
                "eve:passWithSpaces 123:gezd gnbv gy3t qojq\n",
                "frank:pass:not_a_totp_short\n",
                "{cookie}\n",
                "grace:{cookie}\n",
                "heidi:secretPass:{cookie}\n",
                "Cookie: .ROBLOSECURITY={cookie}; Path=/\n",
                "ivan:email@domain.com:pass\n",
                "judy:upperPASS:MFRGGZDFMZTWQ2LK==\n",
                "malformed_single_token\n",
                ":missing_username\n",
                "missing_password:\n"
            ),
            cookie = cookie_body
        );

        let batch = AccountInputParser::parse_lines(&input);
        assert_eq!(batch.records.len(), 12);
        assert_eq!(batch.rejected_lines.len(), 3);

        // alice:simplePass1
        assert_eq!(batch.records[0].username, "alice");
        assert_eq!(
            batch.records[0].password.as_ref().map(SecretString::expose_secret),
            Some("simplePass1")
        );

        // bob:pass:with:colons@99 (preserves internal colons)
        assert_eq!(batch.records[1].username, "bob");
        assert_eq!(
            batch.records[1].password.as_ref().map(SecretString::expose_secret),
            Some("pass:with:colons@99")
        );
        assert!(batch.records[1].totp_secret.is_none());

        // charlie:P@ss:Word!:JBSWY3DPEHPK3PXP (preserves colon in password + extracts Base32 TOTP)
        assert_eq!(batch.records[2].username, "charlie");
        assert_eq!(
            batch.records[2].password.as_ref().map(SecretString::expose_secret),
            Some("P@ss:Word!")
        );
        assert_eq!(
            batch.records[2].totp_secret.as_ref().map(SecretString::expose_secret),
            Some("JBSWY3DPEHPK3PXP")
        );

        // dave:myPass2026:123456 (static 6-digit code)
        assert_eq!(
            batch.records[3].totp_secret.as_ref().map(SecretString::expose_secret),
            Some("123456")
        );

        // frank:pass:not_a_totp_short (underscores are not valid Base32 -> kept as password)
        assert_eq!(
            batch.records[5].password.as_ref().map(SecretString::expose_secret),
            Some("pass:not_a_totp_short")
        );

        // Raw cookie, user:cookie, user:pass:cookie, and Cookie: header
        assert_eq!(batch.records[6].login_source, AccountLoginSource::Cookie);
        assert_eq!(batch.records[7].username, "grace");
        assert_eq!(batch.records[8].username, "heidi");
        assert_eq!(
            batch.records[8].password.as_ref().map(SecretString::expose_secret),
            Some("secretPass")
        );
        assert_eq!(
            batch.records[9].security_token.as_ref().map(SecretString::expose_secret),
            Some(cookie_body)
        );

        // 4-column round-trip formats: user:pass:totp:cookie and user:pass::cookie (with ':' inside password).
        let four_col = format!(
            "kate:P@ss:2026:JBSWY3DPEHPK3PXP:{cookie_body}\nliam:Col:onPass::{cookie_body}\n"
        );
        let parsed4 = AccountInputParser::parse_lines(&four_col);
        assert_eq!(parsed4.records.len(), 2);
        assert_eq!(parsed4.records[0].login_source, AccountLoginSource::UserPass);
        assert_eq!(parsed4.records[0].password.as_ref().map(SecretString::expose_secret), Some("P@ss:2026"));
        assert_eq!(parsed4.records[0].totp_secret.as_ref().map(SecretString::expose_secret), Some("JBSWY3DPEHPK3PXP"));
        assert_eq!(parsed4.records[1].login_source, AccountLoginSource::UserPass);
        assert_eq!(parsed4.records[1].password.as_ref().map(SecretString::expose_secret), Some("Col:onPass"));
        assert!(parsed4.records[1].totp_secret.is_none());
    }
}
