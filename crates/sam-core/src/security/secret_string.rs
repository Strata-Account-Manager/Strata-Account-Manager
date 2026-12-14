//! Zeroizing secret string wrapper enforcing memory and log redaction hygiene.
//!
//! `SecretString` intentionally does NOT implement `serde::Serialize` directly so
//! credentials cannot accidentally leak into JSON logs or IPC responses. Encrypted
//! vault persistence uses the crate-internal `vault_secret_serde` helper exclusively.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-13): Add constant_time_eq_str helper for allocation-free Bearer token and PIN checks.
//! - 1.0.2 (2026-12-13): Rename vault_secret_serde helpers to serialize/deserialize for serde(with).
//! - 1.0.1 (2026-12-13): Remove internal rule reference from module docs.
//! - 1.0.0 (2026-12-13): Initial zeroize-backed SecretString with redacted Debug/Display.

use std::fmt;
use zeroize::Zeroizing;

/// Placeholder rendered whenever a secret value is formatted for logs or debugging.
pub const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

/// Memory-scrubbed string container for `.ROBLOSECURITY`, passwords, TOTP secrets, and tokens.
#[derive(Clone)]
pub struct SecretString {
    inner: Zeroizing<String>,
}

impl SecretString {
    /// Wraps a sensitive string so its backing buffer is wiped on drop.
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            inner: Zeroizing::new(value.into()),
        }
    }

    /// Explicitly exposes the raw secret value for authenticated operations only.
    pub fn expose_secret(&self) -> &str {
        self.inner.as_str()
    }

    /// Returns true if the underlying secret contains zero bytes.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Returns the byte length of the underlying secret without exposing its bytes.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Compares this secret with `candidate` in constant time without allocating.
    pub fn constant_time_eq_str(&self, candidate: &str) -> bool {
        constant_time_eq(self.inner.as_bytes(), candidate.as_bytes())
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_PLACEHOLDER)
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_PLACEHOLDER)
    }
}

impl PartialEq for SecretString {
    fn eq(&self, other: &Self) -> bool {
        constant_time_eq(self.inner.as_bytes(), other.inner.as_bytes())
    }
}

impl Eq for SecretString {}

/// Constant-time byte comparison to avoid timing side channels on secrets.
fn constant_time_eq(lhs: &[u8], rhs: &[u8]) -> bool {
    if lhs.len() != rhs.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in lhs.iter().zip(rhs.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Crate-internal serde bridge strictly for encrypted vault payloads.
pub(crate) mod vault_secret_serde {
    use super::SecretString;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Serializes an optional `SecretString` for encrypted-at-rest vault storage.
    pub fn serialize<S>(value: &Option<SecretString>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match value {
            Some(secret) => serializer.serialize_some(secret.expose_secret()),
            None => serializer.serialize_none(),
        }
    }

    /// Deserializes an optional `SecretString` from an encrypted-at-rest vault payload.
    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<SecretString>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Option::<String>::deserialize(deserializer)?;
        Ok(raw.map(SecretString::new))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_display_never_reveal_secret_material() {
        let secret = SecretString::new("super-secret-password-999");
        assert_eq!(format!("{secret}"), "[REDACTED]");
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert!(!format!("{secret:?}").contains("super-secret"));
        assert_eq!(secret.expose_secret(), "super-secret-password-999");
        assert_eq!(secret.len(), 25);
        assert!(!secret.is_empty());
    }

    #[test]
    fn constant_time_equality_behaves_accurately() {
        let a = SecretString::new("token-alpha-123");
        let b = SecretString::new("token-alpha-123");
        let c = SecretString::new("token-alpha-124");
        let d = SecretString::new("short");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
    }
}
