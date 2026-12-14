//! Sensitive-data redactor scrubbing cookies, tokens, and proxy credentials from diagnostics.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal rule reference from module docs.
//! - 1.0.0 (2026-12-13): Initial compiled regex redactor covering Roblox cookies, headers, URI creds, and JSON fields.

use crate::security::{REDACTED_PLACEHOLDER, SecretString};
use regex::Regex;
use std::sync::OnceLock;

struct RedactionPattern {
    regex: Regex,
    replacement: &'static str,
}

static PATTERNS: OnceLock<Vec<RedactionPattern>> = OnceLock::new();

fn compiled_patterns() -> &'static [RedactionPattern] {
    PATTERNS.get_or_init(|| {
        let specs: &[(&str, &str)] = &[
            // Roblox .ROBLOSECURITY warning-prefixed token anywhere in text.
            (
                r"_\|WARNING:-DO-NOT-SHARE-THIS\.[^\s,;'\x22\]\)\}]+",
                REDACTED_PLACEHOLDER,
            ),
            // .ROBLOSECURITY cookie assignment in Cookie / Set-Cookie headers.
            (
                r"(?i)(\.ROBLOSECURITY\s*=\s*)([^\s;,'\x22]+)",
                "${1}[REDACTED]",
            ),
            // Authorization / Proxy-Authorization Bearer, Basic, or Token headers.
            (
                r"(?i)((?:Proxy-)?Authorization\s*:\s*(?:Bearer|Basic|Token)\s+)([^\s\r\n]+)",
                "${1}[REDACTED]",
            ),
            // Standalone Bearer token mentions.
            (
                r"(?i)(Bearer\s+)([A-Za-z0-9\-._~+/]+=*)",
                "${1}[REDACTED]",
            ),
            // Embedded proxy or HTTP credentials inside URLs (scheme://user:pass@host).
            (
                r"(?i)((?:https?|socks4a?|socks5h?)://)([^:@\s/]+):([^@\s/]+)@",
                "${1}[REDACTED]:[REDACTED]@",
            ),
            // Sensitive JSON key-value pairs accidentally printed in diagnostics.
            (
                r#"(?i)("(?:security_token|password|totp_secret|cookie|proxy_password|bearer_token|privateKey)"\s*:\s*")([^"]*)(")"#,
                "${1}[REDACTED]${3}",
            ),
        ];

        specs
            .iter()
            .filter_map(|(pattern, replacement)| {
                Regex::new(pattern).ok().map(|regex| RedactionPattern {
                    regex,
                    replacement,
                })
            })
            .collect()
    })
}

/// Stateless utility service that scrubs credential material before logging or display.
pub struct SensitiveDataRedactor;

impl SensitiveDataRedactor {
    /// Redacts all recognized Roblox cookies, authorization headers, proxy URIs, and secret JSON fields.
    pub fn redact_str(input: &str) -> String {
        let mut current = input.to_owned();
        for rule in compiled_patterns() {
            current = rule
                .regex
                .replace_all(&current, rule.replacement)
                .into_owned();
        }
        current
    }

    /// Redacts all standard patterns plus any explicit in-memory `SecretString` values.
    pub fn redact_with_secrets(input: &str, secrets: &[&SecretString]) -> String {
        let mut current = Self::redact_str(input);
        for secret in secrets {
            let raw = secret.expose_secret();
            if raw.len() >= 4 {
                current = current.replace(raw, REDACTED_PLACEHOLDER);
            }
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_roblosecurity_proxy_uri_headers_and_json() {
        let sample = concat!(
            "Cookie: .ROBLOSECURITY=_|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items.|_AABBCC112233; ",
            "Proxy-Authorization: Basic dXNlcjpwYXNz | ",
            "Authorization: Bearer tok_987654321 | ",
            "socks5h://alice:MyP4ssword!@proxy.example.com:1080 | ",
            r#"{"password":"rawPassword42","totp_secret":"JBSWY3DPEHPK3PXP"}"#
        );

        let cleaned = SensitiveDataRedactor::redact_str(sample);
        assert!(!cleaned.contains("AABBCC112233"));
        assert!(!cleaned.contains("dXNlcjpwYXNz"));
        assert!(!cleaned.contains("tok_987654321"));
        assert!(!cleaned.contains("MyP4ssword!"));
        assert!(!cleaned.contains("alice:"));
        assert!(!cleaned.contains("rawPassword42"));
        assert!(!cleaned.contains("JBSWY3DPEHPK3PXP"));
        assert!(cleaned.contains("proxy.example.com:1080"));
        assert!(cleaned.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_explicit_secret_instances() {
        let secret = SecretString::new("myCustomManualSecret");
        let text = "Unexpected panic near myCustomManualSecret in worker";
        let cleaned = SensitiveDataRedactor::redact_with_secrets(text, &[&secret]);
        assert!(!cleaned.contains("myCustomManualSecret"));
        assert!(cleaned.contains("[REDACTED]"));
    }
}
