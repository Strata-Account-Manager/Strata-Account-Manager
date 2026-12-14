//! Discovers installed Windows Roblox clients and compatible launchers (Official, Bloxstrap, Fishstrap).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial WindowsClientChannelDetector scanning LocalAppData and custom executable paths.

use sam_core::launcher::ClientChannelInfo;
use std::path::{Path, PathBuf};

/// Discovers installed Roblox desktop clients and bootstrapper launchers on Windows.
pub struct WindowsClientChannelDetector;

impl WindowsClientChannelDetector {
    /// Scans `%LocalAppData%` and optional user-defined custom executables.
    pub fn discover(custom_executables: &[PathBuf]) -> Vec<ClientChannelInfo> {
        let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        Self::discover_in_root(local_app.as_deref(), custom_executables)
    }

    /// Deterministic discovery under `local_app_data` for production and unit testing.
    pub fn discover_in_root(
        local_app_data: Option<&Path>,
        custom_executables: &[PathBuf],
    ) -> Vec<ClientChannelInfo> {
        let mut channels = Vec::new();

        if let Some(root) = local_app_data {
            if let Some(official_exe) = find_latest_official_player(&root.join("Roblox").join("Versions")) {
                let settings_dir = official_exe.parent().map(|p| p.join("ClientSettings"));
                channels.push(ClientChannelInfo {
                    id: "official_roblox".to_owned(),
                    display_name: "Official Roblox Player".to_owned(),
                    executable_path: official_exe,
                    client_settings_dir: settings_dir,
                    available: true,
                });
            }

            let bloxstrap = root.join("Bloxstrap").join("Bloxstrap.exe");
            if bloxstrap.is_file() {
                channels.push(ClientChannelInfo {
                    id: "bloxstrap".to_owned(),
                    display_name: "Bloxstrap".to_owned(),
                    executable_path: bloxstrap,
                    client_settings_dir: Some(
                        root.join("Bloxstrap")
                            .join("Modifications")
                            .join("ClientSettings"),
                    ),
                    available: true,
                });
            }

            let fishstrap = root.join("Fishstrap").join("Fishstrap.exe");
            if fishstrap.is_file() {
                channels.push(ClientChannelInfo {
                    id: "fishstrap".to_owned(),
                    display_name: "Fishstrap".to_owned(),
                    executable_path: fishstrap,
                    client_settings_dir: Some(
                        root.join("Fishstrap")
                            .join("Modifications")
                            .join("ClientSettings"),
                    ),
                    available: true,
                });
            }
        }

        for (idx, custom) in custom_executables.iter().enumerate() {
            let exists = custom.is_file();
            let settings_dir = custom.parent().map(|p| p.join("ClientSettings"));
            channels.push(ClientChannelInfo {
                id: format!("custom_{}", idx + 1),
                display_name: custom
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| format!("Custom ({n})"))
                    .unwrap_or_else(|| format!("Custom Client {}", idx + 1)),
                executable_path: custom.clone(),
                client_settings_dir: settings_dir,
                available: exists,
            });
        }

        channels
    }
}

fn find_latest_official_player(versions_dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(versions_dir).ok()?;
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let exe = entry.path().join("RobloxPlayerBeta.exe");
        if exe.is_file() {
            let modified = exe
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            candidates.push((modified, exe));
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn discovers_official_bloxstrap_fishstrap_and_custom_clients()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let root = dir.path();
        let official_dir = root.join("Roblox").join("Versions").join("version-abcdef123456");
        std::fs::create_dir_all(&official_dir)?;
        std::fs::write(official_dir.join("RobloxPlayerBeta.exe"), b"stub")?;

        let blox_dir = root.join("Bloxstrap");
        std::fs::create_dir_all(&blox_dir)?;
        std::fs::write(blox_dir.join("Bloxstrap.exe"), b"stub")?;

        let fish_dir = root.join("Fishstrap");
        std::fs::create_dir_all(&fish_dir)?;
        std::fs::write(fish_dir.join("Fishstrap.exe"), b"stub")?;

        let custom_exe = root.join("CustomLauncher.exe");
        std::fs::write(&custom_exe, b"stub")?;

        let found = WindowsClientChannelDetector::discover_in_root(Some(root), &[custom_exe]);
        assert_eq!(found.len(), 4);
        assert!(found.iter().any(|c| c.id == "official_roblox" && c.available));
        assert!(found.iter().any(|c| c.id == "bloxstrap" && c.available));
        assert!(found.iter().any(|c| c.id == "fishstrap" && c.available));
        assert!(found.iter().any(|c| c.id == "custom_1" && c.available));
        Ok(())
    }
}
