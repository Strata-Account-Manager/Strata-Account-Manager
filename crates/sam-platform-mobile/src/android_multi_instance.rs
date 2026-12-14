//! Clean Android Multi-Instance package-slot catalog and native Intent / deep-link URI builder.
//!
//! Enables running multiple Roblox clients simultaneously on Android using legitimate OS-level
//! multi-package environments (Global, VNG, Dual Apps, Samsung Secure Folder, Work Profile / Island)
//! combined with Android Split-Screen / Freeform windows — without modifying or repacking any APK.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Use standard-library temporary directory in unit test without requiring `tempfile` dev-dependency.
//! - 1.0.0 (2026-12-14): Initial AndroidMultiInstanceCatalog with persistent `SAMData/android_slots.json` storage and Intent URI builder.

use sam_core::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;
use uuid::Uuid;

/// Represents one installed Roblox client or OS-cloned package slot on Android.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AndroidPackageSlot {
    /// Persistent slot UUID.
    pub slot_id: Uuid,
    /// Human-readable label (e.g., `Roblox Global`, `Roblox VNG`, `Dual App Clone 1`).
    pub label: String,
    /// Valid Android application package ID (e.g., `com.roblox.client`).
    pub package_name: String,
    /// Optional user note (e.g., `Samsung Secure Folder` or `MIUI Dual App`).
    #[serde(default)]
    pub notes: String,
    /// True for built-in default packages (`com.roblox.client`, `com.roblox.client.vnggames`).
    #[serde(default)]
    pub builtin: bool,
}

/// Manages persistent Android multi-instance package slots in `SAMData/android_slots.json`.
pub struct AndroidMultiInstanceCatalog;

impl AndroidMultiInstanceCatalog {
    /// Returns the built-in official Android Roblox packages.
    pub fn default_slots() -> Vec<AndroidPackageSlot> {
        vec![
            AndroidPackageSlot {
                slot_id: Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0001),
                label: "Roblox Global (Official)".to_owned(),
                package_name: "com.roblox.client".to_owned(),
                notes: "Primary Google Play Roblox client".to_owned(),
                builtin: true,
            },
            AndroidPackageSlot {
                slot_id: Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0002),
                label: "Roblox VNG (Vietnam Official)".to_owned(),
                package_name: "com.roblox.client.vnggames".to_owned(),
                notes: "Separate official regional package (can run side-by-side with Global)".to_owned(),
                builtin: true,
            },
        ]
    }

    /// Loads `SAMData/android_slots.json` or returns built-in defaults if not yet saved.
    pub fn load(data_dir: &Path) -> Vec<AndroidPackageSlot> {
        let path = data_dir.join("android_slots.json");
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<AndroidPackageSlot>>(&raw).ok())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(Self::default_slots)
    }

    /// Atomically persists the Android package slot list into `SAMData/android_slots.json`.
    pub fn save(data_dir: &Path, slots: &[AndroidPackageSlot]) -> SamResult<()> {
        std::fs::create_dir_all(data_dir)?;
        let path = data_dir.join("android_slots.json");
        let encoded = serde_json::to_string_pretty(slots)
            .map_err(|err| SamError::storage_io(format!("Failed serializing android_slots.json: {err}")))?;
        let tmp = path.with_extension("json.tmp");
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(encoded.as_bytes())?;
            f.sync_all()?;
        }
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Validates an Android package identifier (two or more dot-separated identifier segments).
    pub fn validate_package_name(pkg: &str) -> SamResult<String> {
        let cleaned = pkg.trim();
        let parts: Vec<&str> = cleaned.split('.').collect();
        let valid = parts.len() >= 2
            && cleaned.len() <= 128
            && parts.iter().all(|seg| {
                !seg.is_empty()
                    && seg.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                    && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
        if !valid {
            return Err(SamError::invalid_input(
                "Invalid Android package name (expected format like com.roblox.client)",
            ));
        }
        Ok(cleaned.to_owned())
    }

    /// Builds a standard Android `intent://` URI targeting a specific Roblox/clone package name.
    pub fn build_android_intent_uri(
        package_name: &str,
        place_id: u64,
        job_id: Option<&str>,
    ) -> SamResult<String> {
        let pkg = Self::validate_package_name(package_name)?;
        if place_id == 0 {
            return Err(SamError::invalid_input("Place ID must be greater than zero"));
        }
        let mut query = format!("placeId={place_id}");
        if let Some(job) = job_id.map(str::trim).filter(|s| !s.is_empty()) {
            query.push_str("&gameInstanceId=");
            query.push_str(job);
        }
        Ok(format!(
            "intent://experiences/start?{query}#Intent;scheme=roblox;package={pkg};end"
        ))
    }

    /// Builds a universal `roblox://` deep-link URI supported by both iOS and Android.
    pub fn build_universal_deeplink(place_id: u64, job_id: Option<&str>) -> SamResult<String> {
        if place_id == 0 {
            return Err(SamError::invalid_input("Place ID must be greater than zero"));
        }
        let mut url = format!("roblox://experiences/start?placeId={place_id}");
        if let Some(job) = job_id.map(str::trim).filter(|s| !s.is_empty()) {
            url.push_str("&gameInstanceId=");
            url.push_str(job);
        }
        Ok(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_packages_and_builds_android_intent_uris() {
        let dir = std::env::temp_dir().join(format!("sam-mobile-slots-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create test dir");
        let mut slots = AndroidMultiInstanceCatalog::load(&dir);
        assert_eq!(slots.len(), 2);

        let pkg = AndroidMultiInstanceCatalog::validate_package_name("com.roblox.client.clone1").expect("valid");
        assert!(AndroidMultiInstanceCatalog::validate_package_name("invalid pkg!").is_err());

        slots.push(AndroidPackageSlot {
            slot_id: Uuid::new_v4(),
            label: "Dual App Clone 1".to_owned(),
            package_name: pkg.clone(),
            notes: "MIUI Dual Apps".to_owned(),
            builtin: false,
        });
        AndroidMultiInstanceCatalog::save(&dir, &slots).expect("save");
        assert_eq!(AndroidMultiInstanceCatalog::load(&dir).len(), 3);

        let uri = AndroidMultiInstanceCatalog::build_android_intent_uri(&pkg, 2753915549, Some("job-abc"))
            .expect("intent");
        assert_eq!(
            uri,
            "intent://experiences/start?placeId=2753915549&gameInstanceId=job-abc#Intent;scheme=roblox;package=com.roblox.client.clone1;end"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
