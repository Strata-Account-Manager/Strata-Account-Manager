//! Atomic JSON patcher for Roblox `ClientSettings/ClientAppSettings.json` FastFlags.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial FastFlagsPatcher preserving existing user FastFlags via atomic merge.

use sam_core::error::{SamError, SamResult};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Standard Roblox FPS cap FastFlag key.
pub const TARGET_FPS_FAST_FLAG: &str = "DFIntTaskSchedulerTargetFps";

/// Merges FastFlags atomically into `ClientSettings/ClientAppSettings.json` without losing user flags.
pub struct FastFlagsPatcher;

impl FastFlagsPatcher {
    /// Applies `target_fps` (when `Some`) and `custom_flags` into `client_settings_dir/ClientAppSettings.json`.
    pub fn apply(
        client_settings_dir: &Path,
        target_fps: Option<u32>,
        custom_flags: &BTreeMap<String, Value>,
    ) -> SamResult<PathBuf> {
        fs::create_dir_all(client_settings_dir)?;
        let target_file = client_settings_dir.join("ClientAppSettings.json");

        let mut merged: Map<String, Value> = if target_file.exists() {
            let existing = fs::read_to_string(&target_file)?;
            if existing.trim().is_empty() {
                Map::new()
            } else {
                serde_json::from_str::<Value>(&existing)
                    .map_err(|err| {
                        SamError::config(format!(
                            "Existing ClientAppSettings.json is not valid JSON: {err}"
                        ))
                    })?
                    .as_object()
                    .cloned()
                    .ok_or_else(|| {
                        SamError::config("Existing ClientAppSettings.json must be a JSON object")
                    })?
            }
        } else {
            Map::new()
        };

        if let Some(fps) = target_fps {
            let bounded = fps.clamp(15, 999);
            merged.insert(TARGET_FPS_FAST_FLAG.to_owned(), Value::from(bounded));
        }

        for (key, value) in custom_flags {
            let trimmed = key.trim();
            if !trimmed.is_empty() {
                merged.insert(trimmed.to_owned(), value.clone());
            }
        }

        let serialized = serde_json::to_string_pretty(&Value::Object(merged))
            .map_err(|err| SamError::internal(format!("Failed serializing FastFlags: {err}")))?;
        write_atomic_text(&target_file, &serialized)?;
        Ok(target_file)
    }
}

fn write_atomic_text(target: &Path, content: &str) -> SamResult<()> {
    let tmp_path = target.with_extension("json.tmp");
    {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
    }

    if let Err(_rename_err) = fs::rename(&tmp_path, target) {
        // On Windows, `rename` can fail if the destination already exists.
        fs::copy(&tmp_path, target)?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn merges_fast_flags_atomically_without_clobbering_existing_entries()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let settings_dir = dir.path().join("ClientSettings");
        fs::create_dir_all(&settings_dir)?;
        let existing_file = settings_dir.join("ClientAppSettings.json");
        fs::write(
            &existing_file,
            r#"{"FFlagDebugGraphicsPreferVulkan": true, "DFIntTaskSchedulerTargetFps": 60}"#,
        )?;

        let mut custom = BTreeMap::new();
        custom.insert("FFlagDisablePostFx".to_owned(), json!(true));

        let out = FastFlagsPatcher::apply(&settings_dir, Some(240), &custom)?;
        assert_eq!(out, existing_file);

        let parsed: Value = serde_json::from_str(&fs::read_to_string(&out)?)?;
        assert_eq!(parsed["FFlagDebugGraphicsPreferVulkan"], json!(true));
        assert_eq!(parsed["DFIntTaskSchedulerTargetFps"], json!(240));
        assert_eq!(parsed["FFlagDisablePostFx"], json!(true));
        Ok(())
    }
}
