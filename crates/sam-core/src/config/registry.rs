//! Centralized validated configuration registry with atomic persistence.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task/decision tags from module docs.
//! - 1.0.0 (2026-12-13): Initial ConfigRegistry supporting TOML/JSON atomic save and schema bounds.

use crate::config::{ConfigDescriptor, ConfigValue, default_descriptors};
use crate::error::{SamError, SamResult};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

/// Central configuration registry enforcing schema types, bounds, and immutable constants.
#[derive(Debug, Clone)]
pub struct ConfigRegistry {
    descriptors: BTreeMap<&'static str, ConfigDescriptor>,
    values: BTreeMap<String, ConfigValue>,
}

impl ConfigRegistry {
    /// Initializes a registry populated with all canonical `SAM` default values.
    pub fn with_defaults() -> Self {
        let mut descriptors = BTreeMap::new();
        let mut values = BTreeMap::new();
        for descriptor in default_descriptors() {
            values.insert(descriptor.key.to_owned(), descriptor.default_value.clone());
            descriptors.insert(descriptor.key, descriptor);
        }
        Self {
            descriptors,
            values,
        }
    }

    /// Returns all registered configuration descriptors in deterministic key order.
    pub fn descriptors(&self) -> impl Iterator<Item = &ConfigDescriptor> {
        self.descriptors.values()
    }

    /// Reads the raw [`ConfigValue`] for `key`.
    pub fn get(&self, key: &str) -> SamResult<&ConfigValue> {
        self.values
            .get(key)
            .ok_or_else(|| SamError::config(format!("Unknown configuration key '{key}'")))
    }

    /// Reads a string configuration value for `key`.
    pub fn get_str(&self, key: &str) -> SamResult<&str> {
        self.get(key)?.as_str().ok_or_else(|| {
            SamError::config(format!("Configuration key '{key}' is not a string value"))
        })
    }

    /// Reads an integer configuration value for `key`.
    pub fn get_i64(&self, key: &str) -> SamResult<i64> {
        self.get(key)?.as_i64().ok_or_else(|| {
            SamError::config(format!("Configuration key '{key}' is not an integer value"))
        })
    }

    /// Reads a boolean configuration value for `key`.
    pub fn get_bool(&self, key: &str) -> SamResult<bool> {
        self.get(key)?.as_bool().ok_or_else(|| {
            SamError::config(format!("Configuration key '{key}' is not a boolean value"))
        })
    }

    /// Validates and updates `key` with `value`, rejecting immutable or out-of-range inputs.
    pub fn set(&mut self, key: &str, value: ConfigValue) -> SamResult<()> {
        let descriptor = self
            .descriptors
            .get(key)
            .ok_or_else(|| SamError::config(format!("Unknown configuration key '{key}'")))?;
        descriptor.validate(&value)?;
        self.values.insert(key.to_owned(), value);
        Ok(())
    }

    /// Persists all non-immutable configuration entries atomically as TOML.
    pub fn save_toml_atomic(&self, path: &Path) -> SamResult<()> {
        let export = self.mutable_snapshot();
        let encoded = toml::to_string_pretty(&export)
            .map_err(|err| SamError::config(format!("Failed to serialize TOML config: {err}")))?;
        write_atomic_text(path, &encoded)
    }

    /// Loads and validates configuration overrides from a TOML file on disk.
    pub fn load_toml(path: &Path) -> SamResult<Self> {
        let raw = fs::read_to_string(path)?;
        let parsed: BTreeMap<String, ConfigValue> = toml::from_str(&raw)
            .map_err(|err| SamError::config(format!("Failed to parse TOML config: {err}")))?;
        Self::from_overrides(parsed)
    }

    /// Persists all non-immutable configuration entries atomically as formatted JSON.
    pub fn save_json_atomic(&self, path: &Path) -> SamResult<()> {
        let export = self.mutable_snapshot();
        let encoded = serde_json::to_string_pretty(&export)
            .map_err(|err| SamError::config(format!("Failed to serialize JSON config: {err}")))?;
        write_atomic_text(path, &encoded)
    }

    /// Loads and validates configuration overrides from a JSON file on disk.
    pub fn load_json(path: &Path) -> SamResult<Self> {
        let raw = fs::read_to_string(path)?;
        let parsed: BTreeMap<String, ConfigValue> = serde_json::from_str(&raw)
            .map_err(|err| SamError::config(format!("Failed to parse JSON config: {err}")))?;
        Self::from_overrides(parsed)
    }

    fn mutable_snapshot(&self) -> BTreeMap<String, ConfigValue> {
        self.values
            .iter()
            .filter(|(key, _)| {
                self.descriptors
                    .get(key.as_str())
                    .is_some_and(|desc| !desc.immutable)
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    fn from_overrides(overrides: BTreeMap<String, ConfigValue>) -> SamResult<Self> {
        let mut registry = Self::with_defaults();
        for (key, value) in overrides {
            registry.set(&key, value)?;
        }
        Ok(registry)
    }
}

impl Default for ConfigRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

fn write_atomic_text(path: &Path, content: &str) -> SamResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let tmp_path = path.with_extension("tmp");
    let mut file = File::create(&tmp_path)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    drop(file);

    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn enforces_bounds_immutability_and_round_trips_toml_and_json()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut cfg = ConfigRegistry::with_defaults();
        assert_eq!(cfg.get_str("brand.abbreviation")?, "SAM");
        assert_eq!(cfg.get_i64("region.geo_ip_timeout_ms")?, 2_500);

        // Immutable brand constant must reject mutation.
        assert!(
            cfg.set(
                "brand.app_name",
                ConfigValue::String("Tampered Name".to_owned())
            )
            .is_err()
        );
        // Out-of-bounds integer must be rejected.
        assert!(
            cfg.set("region.geo_ip_timeout_ms", ConfigValue::Integer(10))
                .is_err()
        );
        assert!(
            cfg.set("tools.batch_max_concurrency", ConfigValue::Integer(99))
                .is_err()
        );
        // Type mismatch must be rejected.
        assert!(
            cfg.set("region.vietnam_guard_enabled", ConfigValue::Integer(1))
                .is_err()
        );

        cfg.set("region.geo_ip_timeout_ms", ConfigValue::Integer(4_000))?;
        cfg.set("launch.shuffle_lowest_server", ConfigValue::Boolean(true))?;

        let dir = tempdir()?;
        let toml_path = dir.path().join("sam-config.toml");
        cfg.save_toml_atomic(&toml_path)?;
        let loaded_toml = ConfigRegistry::load_toml(&toml_path)?;
        assert_eq!(loaded_toml.get_i64("region.geo_ip_timeout_ms")?, 4_000);
        assert!(loaded_toml.get_bool("launch.shuffle_lowest_server")?);

        let json_path = dir.path().join("sam-config.json");
        cfg.save_json_atomic(&json_path)?;
        let loaded_json = ConfigRegistry::load_json(&json_path)?;
        assert_eq!(loaded_json.get_i64("region.geo_ip_timeout_ms")?, 4_000);
        Ok(())
    }
}
