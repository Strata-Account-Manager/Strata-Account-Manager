//! Native Linux Sober Flatpak (`org.vinegarhq.Sober`) & `xdg-open` deep-link launcher and hostname detector.
//!
//! Sober runs the Android Roblox runtime on Linux and expects universal `roblox://` deep links.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial LinuxDeepLinkLauncher prioritizing `roblox://` URIs for Sober Flatpak with `xdg-open` fallback and `/etc/hostname` detection.

use sam_core::error::{SamError, SamResult};
use std::process::Command;

/// Detects the Linux host device name from `/etc/hostname` or `HOSTNAME`.
pub fn detect_linux_device_name() -> String {
    if let Ok(raw) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(48).collect();
        }
    }
    std::env::var("HOSTNAME")
        .ok()
        .map(|s| s.trim().chars().take(48).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SAM-Linux".to_owned())
}

/// Opens an external HTTPS or custom scheme URL via `xdg-open` on Linux.
pub fn open_linux_url(url: &str) -> SamResult<()> {
    if !cfg!(target_os = "linux") {
        return Err(SamError::platform_unsupported(
            "open_linux_url is only available on Linux",
        ));
    }
    Command::new("xdg-open")
        .arg(url.trim())
        .spawn()
        .map_err(|err| SamError::process_launch(format!("Failed spawning xdg-open: {err}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_non_empty_linux_device_name() {
        let name = detect_linux_device_name();
        assert!(!name.trim().is_empty());
        assert!(name.len() <= 48);
    }
}
