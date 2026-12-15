//! Typed configuration value and descriptor validation rules.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-16): Permit empty values for optional string configuration keys whose default value is empty.
//! - 1.0.2 (2026-12-13): Normalize documentation comments for public release.
//! - 1.0.1 (2026-12-13): Extract default_descriptors table into config/defaults.rs.
//! - 1.0.0 (2026-12-13): Initial ConfigValue, ConfigDescriptor, and canonical SAM defaults.

use crate::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};

/// Strongly-typed configuration value stored in [`crate::config::ConfigRegistry`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfigValue {
    /// Boolean toggle value.
    Boolean(bool),
    /// Signed 64-bit integer value.
    Integer(i64),
    /// UTF-8 string value (URLs, channel names, theme identifiers).
    String(String),
}

impl ConfigValue {
    /// Returns the string slice if this value is [`ConfigValue::String`].
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the integer if this value is [`ConfigValue::Integer`].
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Integer(n) => Some(*n),
            _ => None,
        }
    }

    /// Returns the boolean if this value is [`ConfigValue::Boolean`].
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Boolean(b) => Some(*b),
            _ => None,
        }
    }

    /// Returns the human-readable type label for validation diagnostics.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Boolean(_) => "boolean",
            Self::Integer(_) => "integer",
            Self::String(_) => "string",
        }
    }
}

/// Metadata and validation bounds for a single configuration key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDescriptor {
    /// Unique dot-separated key name.
    pub key: &'static str,
    /// English description displayed in Settings and documentation.
    pub description: &'static str,
    /// Default value applied when not explicitly overridden.
    pub default_value: ConfigValue,
    /// Optional inclusive lower bound for integer values.
    pub min_i64: Option<i64>,
    /// Optional inclusive upper bound for integer values.
    pub max_i64: Option<i64>,
    /// When true, runtime callers cannot mutate this constant key.
    pub immutable: bool,
}

impl ConfigDescriptor {
    /// Validates a candidate value against this descriptor's immutability, type, and numeric bounds.
    pub fn validate(&self, candidate: &ConfigValue) -> SamResult<()> {
        if self.immutable {
            return Err(SamError::config(format!(
                "Configuration key '{}' is immutable and cannot be modified",
                self.key
            )));
        }

        if self.default_value.type_name() != candidate.type_name() {
            return Err(SamError::config(format!(
                "Configuration key '{}' expects {}, got {}",
                self.key,
                self.default_value.type_name(),
                candidate.type_name()
            )));
        }

        if let ConfigValue::Integer(value) = candidate {
            if let Some(min) = self.min_i64
                && *value < min
            {
                return Err(SamError::config(format!(
                    "Configuration key '{}' value {} is below minimum {}",
                    self.key, value, min
                )));
            }
            if let Some(max) = self.max_i64
                && *value > max
            {
                return Err(SamError::config(format!(
                    "Configuration key '{}' value {} exceeds maximum {}",
                    self.key, value, max
                )));
            }
        }

        let allows_empty =
            matches!(&self.default_value, ConfigValue::String(default) if default.is_empty());
        if let ConfigValue::String(text) = candidate
            && !allows_empty
            && text.trim().is_empty()
        {
            return Err(SamError::config(format!(
                "Configuration key '{}' cannot be empty",
                self.key
            )));
        }

        Ok(())
    }
}
