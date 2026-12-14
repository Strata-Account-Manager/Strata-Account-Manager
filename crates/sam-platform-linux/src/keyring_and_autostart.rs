//! Native Linux Secret Service wrapper (`secret-tool`) and XDG Autostart (`.desktop`) manager.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial LinuxSecretServiceManager and LinuxAutoStartManager (`~/.config/autostart`).

use sam_core::error::{SamError, SamResult};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SECRET_ATTR_APP: &str = "sam_vault_app";
const SECRET_ATTR_VAL: &str = "strata-account-manager";
const DESKTOP_FILENAME: &str = "strata-account-manager.desktop";

/// Stores and retrieves vault DEK material via FreeDesktop Secret Service (`secret-tool`).
pub struct LinuxSecretServiceManager;

impl LinuxSecretServiceManager {
    /// Stores `plaintext` (hex-encoded) inside the active Linux Secret Service keyring.
    pub fn store_secret(plaintext: &[u8]) -> SamResult<()> {
        if !cfg!(target_os = "linux") {
            return Err(SamError::platform_unsupported(
                "Linux Secret Service is only available on Linux",
            ));
        }
        let hex_val = encode_hex(plaintext);
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label=Strata Account Manager Vault Key",
                SECRET_ATTR_APP,
                SECRET_ATTR_VAL,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| SamError::storage_io(format!("Failed invoking secret-tool: {err}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(hex_val.as_bytes())?;
        }
        let status = child.wait()?;
        if !status.success() {
            return Err(SamError::storage_io(
                "Linux secret-tool store returned non-zero status",
            ));
        }
        Ok(())
    }

    /// Loads the stored hex-encoded vault key from the active Linux Secret Service keyring.
    pub fn load_secret() -> SamResult<Vec<u8>> {
        if !cfg!(target_os = "linux") {
            return Err(SamError::platform_unsupported(
                "Linux Secret Service is only available on Linux",
            ));
        }
        let output = Command::new("secret-tool")
            .args(["lookup", SECRET_ATTR_APP, SECRET_ATTR_VAL])
            .output()
            .map_err(|err| SamError::storage_io(format!("Failed invoking secret-tool: {err}")))?;
        if !output.status.success() {
            return Err(SamError::storage_io(
                "Linux Secret Service entry was not found or keyring is locked",
            ));
        }
        let hex_str = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        decode_hex(&hex_str)
    }
}

/// Manages FreeDesktop XDG Autostart (`~/.config/autostart/strata-account-manager.desktop`).
pub struct LinuxAutoStartManager;

impl LinuxAutoStartManager {
    /// Returns the XDG autostart `.desktop` entry path for the active Linux user.
    pub fn desktop_entry_path() -> SamResult<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or_else(|| SamError::config("Neither XDG_CONFIG_HOME nor HOME is set"))?;
        Ok(base.join("autostart").join(DESKTOP_FILENAME))
    }

    /// Formats a standard FreeDesktop `.desktop` autostart entry for `exe_path`.
    pub fn format_desktop_entry(exe_path: &Path, start_minimized: bool) -> String {
        let exec = if start_minimized {
            format!("\"{}\" --minimized", exe_path.display())
        } else {
            format!("\"{}\"", exe_path.display())
        };
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Strata Account Manager\n\
             Comment=Portable cross-platform account and multi-instance manager\n\
             Exec={exec}\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n"
        )
    }

    /// Returns `true` when the XDG autostart `.desktop` file exists.
    pub fn is_enabled() -> SamResult<bool> {
        Ok(Self::desktop_entry_path()?.is_file())
    }

    /// Enables or disables Start at Login on Linux desktops.
    pub fn set_enabled(enabled: bool, exe_path: &Path, start_minimized: bool) -> SamResult<bool> {
        let path = Self::desktop_entry_path()?;
        if enabled {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let content = Self::format_desktop_entry(exe_path, start_minimized);
            std::fs::write(&path, content)?;
            Ok(true)
        } else {
            if path.is_file() {
                std::fs::remove_file(&path)?;
            }
            Ok(false)
        }
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn decode_hex(raw: &str) -> SamResult<Vec<u8>> {
    if !raw.len().is_multiple_of(2) {
        return Err(SamError::vault_corrupted("Keyring hex payload has odd length"));
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for i in (0..raw.len()).step_by(2) {
        let byte = u8::from_str_radix(&raw[i..i + 2], 16)
            .map_err(|_| SamError::vault_corrupted("Keyring hex payload is invalid"))?;
        out.push(byte);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_xdg_desktop_autostart_and_hex_round_trips() -> Result<(), Box<dyn std::error::Error>>
    {
        let entry = LinuxAutoStartManager::format_desktop_entry(
            Path::new("/usr/local/bin/strata-account-manager"),
            true,
        );
        assert!(entry.contains("[Desktop Entry]"));
        assert!(entry.contains("Exec=\"/usr/local/bin/strata-account-manager\" --minimized"));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"));

        let sample = [0x12u8, 0x34, 0xDE, 0xAD];
        assert_eq!(decode_hex(&encode_hex(&sample))?, sample);
        Ok(())
    }
}
