//! Typed Tauri IPC commands for clean Android Multi-Instance package slots and mobile deep-links.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Add mobile_dispatch_launch_target supporting all LaunchTarget modes (Place, Job, VIP PrivateServer, ExperienceInvite, ShareLinkFallback) across Android & iOS.
//! - 1.0.0 (2026-12-14): Initial mobile_launch_commands managing `SAMData/android_slots.json` and building package-targeted Intent/roblox:// launch URIs.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{LaunchTarget, UniversalDeepLinkBuilder};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;
use tauri::State;
use uuid::Uuid;

/// Persistent Android package slot entry returned to mobile Settings and Accounts views.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AndroidPackageSlotDto {
    /// Persistent slot UUID.
    pub slot_id: Uuid,
    /// Human-readable slot name (e.g., `Roblox Global`, `Dual App Clone 1`).
    pub label: String,
    /// Valid Android package ID (`com.roblox.client`, `com.roblox.client.vnggames`, etc.).
    pub package_name: String,
    /// Optional user note.
    #[serde(default)]
    pub notes: String,
    /// True for built-in official packages.
    #[serde(default)]
    pub builtin: bool,
}

fn default_slots() -> Vec<AndroidPackageSlotDto> {
    vec![
        AndroidPackageSlotDto {
            slot_id: Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0001),
            label: "Roblox Global (Official)".to_owned(),
            package_name: "com.roblox.client".to_owned(),
            notes: "Primary Google Play Roblox client".to_owned(),
            builtin: true,
        },
        AndroidPackageSlotDto {
            slot_id: Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0002),
            label: "Roblox VNG (Vietnam Official)".to_owned(),
            package_name: "com.roblox.client.vnggames".to_owned(),
            notes: "Separate official regional package (runs side-by-side with Global)".to_owned(),
            builtin: true,
        },
    ]
}

fn load_slots(data_dir: &Path) -> Vec<AndroidPackageSlotDto> {
    let path = data_dir.join("android_slots.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<AndroidPackageSlotDto>>(&raw).ok())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(default_slots)
}

fn save_slots(data_dir: &Path, slots: &[AndroidPackageSlotDto]) -> SamResult<()> {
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

fn validate_pkg(raw: &str) -> SamResult<String> {
    let cleaned = raw.trim();
    let parts: Vec<&str> = cleaned.split('.').collect();
    let ok = parts.len() >= 2
        && cleaned.len() <= 128
        && parts.iter().all(|seg| {
            !seg.is_empty()
                && seg.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
    if !ok {
        return Err(SamError::invalid_input(
            "Invalid Android package name (expected e.g. com.roblox.client)",
        ));
    }
    Ok(cleaned.to_owned())
}

/// Lists all configured Android Multi-Instance package slots (`SAMData/android_slots.json`).
#[tauri::command]
pub async fn mobile_list_android_slots(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<AndroidPackageSlotDto>>, ()> {
    Ok(SamCommandResponse::success(load_slots(&state.data_dir)))
}

/// Adds or updates an Android package slot (for Dual Apps, Secure Folder, Work Profile, or Clones).
#[tauri::command]
pub async fn mobile_upsert_android_slot(
    state: State<'_, SamAppState>,
    label: String,
    package_name: String,
    notes: Option<String>,
) -> Result<SamCommandResponse<Vec<AndroidPackageSlotDto>>, ()> {
    let pkg = match validate_pkg(&package_name) {
        Ok(p) => p,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let clean_label = label.trim();
    if clean_label.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Slot label cannot be empty",
        )));
    }
    let mut slots = load_slots(&state.data_dir);
    if let Some(existing) = slots.iter_mut().find(|s| s.package_name.eq_ignore_ascii_case(&pkg)) {
        existing.label = clean_label.chars().take(48).collect();
        existing.notes = notes.unwrap_or_default().trim().chars().take(120).collect();
    } else {
        slots.push(AndroidPackageSlotDto {
            slot_id: Uuid::new_v4(),
            label: clean_label.chars().take(48).collect(),
            package_name: pkg,
            notes: notes.unwrap_or_default().trim().chars().take(120).collect(),
            builtin: false,
        });
    }
    if let Err(err) = save_slots(&state.data_dir, &slots) {
        return Ok(SamCommandResponse::failure(err));
    }
    Ok(SamCommandResponse::success(slots))
}

/// Removes a custom Android package slot by `slot_id` (built-in official slots are preserved).
#[tauri::command]
pub async fn mobile_delete_android_slot(
    state: State<'_, SamAppState>,
    slot_id: Uuid,
) -> Result<SamCommandResponse<Vec<AndroidPackageSlotDto>>, ()> {
    let mut slots = load_slots(&state.data_dir);
    slots.retain(|s| s.slot_id != slot_id || s.builtin);
    if let Err(err) = save_slots(&state.data_dir, &slots) {
        return Ok(SamCommandResponse::failure(err));
    }
    Ok(SamCommandResponse::success(slots))
}

/// Builds a package-targeted Android `intent://` URI or universal `roblox://` deep-link for mobile launch.
#[tauri::command]
pub async fn mobile_build_launch_uri(
    place_id: u64,
    job_id: Option<String>,
    package_name: Option<String>,
) -> Result<SamCommandResponse<String>, ()> {
    if place_id == 0 {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Place ID must be greater than zero",
        )));
    }
    let mut query = format!("placeId={place_id}");
    if let Some(job) = job_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        query.push_str("&gameInstanceId=");
        query.push_str(job);
    }
    if let Some(pkg_raw) = package_name.filter(|s| !s.trim().is_empty()) {
        let pkg = match validate_pkg(&pkg_raw) {
            Ok(p) => p,
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        };
        return Ok(SamCommandResponse::success(format!(
            "intent://experiences/start?{query}#Intent;scheme=roblox;package={pkg};end"
        )));
    }
    Ok(SamCommandResponse::success(format!(
        "roblox://experiences/start?{query}"
    )))
}

/// Complete mobile deep-link payload returned for any `LaunchTarget` (Place, Job, VIP, Invite, ShareLinkFallback).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileDeepLinkDispatchDto {
    /// Target OS identifier (`android`, `ios`, or host OS).
    pub target_os: String,
    /// Primary deep-link URI (`intent://...` on Android when package specified, else `roblox://...`).
    pub primary_uri: String,
    /// Secondary fallback URI (`roblox://...` or HTTPS Universal Link).
    pub fallback_uri: String,
    /// Selected Android package identifier when targeting Android.
    pub android_package: Option<String>,
}

/// Builds a complete deep-link dispatch payload for any `LaunchTarget` across Android & iOS.
#[tauri::command]
pub async fn mobile_dispatch_launch_target(
    target: LaunchTarget,
    android_package: Option<String>,
) -> Result<SamCommandResponse<MobileDeepLinkDispatchDto>, ()> {
    let bundle = match UniversalDeepLinkBuilder::build(&target) {
        Ok(b) => b,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let is_ios = cfg!(target_os = "ios");
    if is_ios {
        return Ok(SamCommandResponse::success(MobileDeepLinkDispatchDto {
            target_os: "ios".to_owned(),
            primary_uri: bundle.universal_scheme_uri,
            fallback_uri: bundle.universal_https_fallback,
            android_package: None,
        }));
    }
    if let Some(pkg_raw) = android_package.filter(|s| !s.trim().is_empty()) {
        let pkg = match validate_pkg(&pkg_raw) {
            Ok(p) => p,
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        };
        let intent = match UniversalDeepLinkBuilder::build_android_intent(&bundle, &pkg) {
            Ok(uri) => uri,
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        };
        return Ok(SamCommandResponse::success(MobileDeepLinkDispatchDto {
            target_os: "android".to_owned(),
            primary_uri: intent,
            fallback_uri: bundle.universal_scheme_uri,
            android_package: Some(pkg),
        }));
    }
    Ok(SamCommandResponse::success(MobileDeepLinkDispatchDto {
        target_os: std::env::consts::OS.to_owned(),
        primary_uri: bundle.universal_scheme_uri,
        fallback_uri: bundle.universal_https_fallback,
        android_package: None,
    }))
}
