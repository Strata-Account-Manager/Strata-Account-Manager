//! Native macOS Launch Services deep-link launcher and ComputerName detector.
//!
//! Passes `roblox-player:` and `roblox://` URIs directly to Launch Services (`open [-n] -a Roblox.app <uri>`)
//! so `Roblox.app` receives the Apple Event URL payload reliably, with `open <uri>` fallback.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial MacOsDeepLinkLauncher and detect_macos_device_name via `scutil --get ComputerName`.

use sam_core::error::{SamError, SamResult};
use std::path::Path;
use std::process::Command;

/// Detects the user-friendly macOS computer name via `scutil --get ComputerName` with hostname fallback.
pub fn detect_macos_device_name() -> String {
    if cfg!(target_os = "macos") {
        if let Ok(out) = Command::new("scutil").args(["--get", "ComputerName"]).output()
            && out.status.success()
        {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !name.is_empty() {
                return name.chars().take(48).collect();
            }
        }
        if let Ok(out) = Command::new("hostname").arg("-s").output()
            && out.status.success()
        {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !name.is_empty() {
                return name.chars().take(48).collect();
            }
        }
    }
    std::env::var("HOSTNAME")
        .ok()
        .map(|s| s.trim().chars().take(48).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SAM-macOS".to_owned())
}

/// Builds a native macOS Launch Services `open` argument vector delivering `uri` as a URL event.
pub fn build_macos_launch_args(
    app_bundle_path: &Path,
    uri: &str,
    multi_instance: bool,
) -> Vec<String> {
    let mut args = Vec::new();
    if multi_instance {
        args.push("-n".to_owned());
    }
    if app_bundle_path.exists() {
        args.push("-a".to_owned());
        args.push(app_bundle_path.to_string_lossy().into_owned());
    }
    args.push(uri.to_owned());
    args
}

/// Opens any external HTTPS or custom scheme URL via macOS Launch Services (`open`).
pub fn open_macos_url(url: &str) -> SamResult<()> {
    if !cfg!(target_os = "macos") {
        return Err(SamError::platform_unsupported(
            "open_macos_url is only available on macOS",
        ));
    }
    Command::new("open")
        .arg(url.trim())
        .spawn()
        .map_err(|err| SamError::process_launch(format!("Failed spawning macOS open: {err}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn builds_launch_services_args_without_breaking_url_events() {
        let args = build_macos_launch_args(
            &PathBuf::from("/nonexistent/Roblox.app"),
            "roblox://experiences/start?placeId=2753915549",
            true,
        );
        assert_eq!(args[0], "-n");
        assert_eq!(
            args.last().map(String::as_str),
            Some("roblox://experiences/start?placeId=2753915549")
        );
        assert!(!args.iter().any(|a| a == "--args"));
    }
}
