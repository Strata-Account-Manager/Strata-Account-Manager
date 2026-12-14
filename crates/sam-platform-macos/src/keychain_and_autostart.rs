//! Native macOS Keychain secret wrapper and LaunchAgent Start-at-Login manager.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Align Keychain service and LaunchAgent label with official reverse-DNS bundle identifier io.github.strataaccountmanager.
//! - 1.0.0 (2026-12-14): Initial MacOsKeychainManager (`security` CLI) and MacOsAutoStartManager (`~/Library/LaunchAgents`).

use sam_core::error::{SamError, SamResult};
use std::path::{Path, PathBuf};
use std::process::Command;

const KEYCHAIN_SERVICE: &str = "io.github.strataaccountmanager.vault";
const KEYCHAIN_ACCOUNT: &str = "sam_vault_dek";
const LAUNCH_AGENT_LABEL: &str = "io.github.strataaccountmanager";

/// Seals and unseals vault key material via macOS Keychain (`/usr/bin/security`).
pub struct MacOsKeychainManager;

impl MacOsKeychainManager {
    /// Stores `plaintext` (hex-encoded) inside the user's macOS login Keychain.
    pub fn store_secret(plaintext: &[u8]) -> SamResult<()> {
        if !cfg!(target_os = "macos") {
            return Err(SamError::platform_unsupported(
                "macOS Keychain is only available on macOS",
            ));
        }
        let hex_val = encode_hex(plaintext);
        let status = Command::new("/usr/bin/security")
            .args([
                "add-generic-password",
                "-U",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                KEYCHAIN_ACCOUNT,
                "-w",
                &hex_val,
            ])
            .status()
            .map_err(|err| SamError::storage_io(format!("Failed invoking security CLI: {err}")))?;
        if !status.success() {
            return Err(SamError::storage_io(
                "macOS Keychain add-generic-password returned non-zero status",
            ));
        }
        Ok(())
    }

    /// Reads the stored hex-encoded vault key material from the user's macOS login Keychain.
    pub fn load_secret() -> SamResult<Vec<u8>> {
        if !cfg!(target_os = "macos") {
            return Err(SamError::platform_unsupported(
                "macOS Keychain is only available on macOS",
            ));
        }
        let output = Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                KEYCHAIN_ACCOUNT,
                "-w",
            ])
            .output()
            .map_err(|err| SamError::storage_io(format!("Failed invoking security CLI: {err}")))?;
        if !output.status.success() {
            return Err(SamError::storage_io(
                "macOS Keychain entry was not found or access was denied",
            ));
        }
        let hex_str = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        decode_hex(&hex_str)
    }
}

/// Manages macOS LaunchAgent (`~/Library/LaunchAgents/io.github.strataaccountmanager.plist`).
pub struct MacOsAutoStartManager;

impl MacOsAutoStartManager {
    /// Returns the LaunchAgent plist path for the active macOS user.
    pub fn plist_path() -> SamResult<PathBuf> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| SamError::config("HOME environment variable is not set"))?;
        Ok(home
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LAUNCH_AGENT_LABEL}.plist")))
    }

    /// Formats a standard macOS LaunchAgent XML property list for `exe_path`.
    pub fn format_plist(exe_path: &Path, start_minimized: bool) -> String {
        let mut args_xml = format!("      <string>{}</string>\n", xml_escape(&exe_path.display().to_string()));
        if start_minimized {
            args_xml.push_str("      <string>--minimized</string>\n");
        }
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n\
             <dict>\n\
               <key>Label</key>\n\
               <string>{LAUNCH_AGENT_LABEL}</string>\n\
               <key>ProgramArguments</key>\n\
               <array>\n\
             {args_xml}\
               </array>\n\
               <key>RunAtLoad</key>\n\
               <true/>\n\
             </dict>\n\
             </plist>\n"
        )
    }

    /// Returns `true` if the LaunchAgent plist currently exists.
    pub fn is_enabled() -> SamResult<bool> {
        Ok(Self::plist_path()?.is_file())
    }

    /// Enables or disables Start at Login on macOS.
    pub fn set_enabled(enabled: bool, exe_path: &Path, start_minimized: bool) -> SamResult<bool> {
        let path = Self::plist_path()?;
        if enabled {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let content = Self::format_plist(exe_path, start_minimized);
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
        return Err(SamError::vault_corrupted("Keychain hex payload has odd length"));
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for i in (0..raw.len()).step_by(2) {
        let byte = u8::from_str_radix(&raw[i..i + 2], 16)
            .map_err(|_| SamError::vault_corrupted("Keychain hex payload is invalid"))?;
        out.push(byte);
    }
    Ok(out)
}

fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_launch_agent_plist_and_hex_round_trips() -> Result<(), Box<dyn std::error::Error>> {
        let plist = MacOsAutoStartManager::format_plist(
            Path::new("/Applications/Strata Account Manager.app/Contents/MacOS/sam"),
            true,
        );
        assert!(plist.contains("<string>io.github.strataaccountmanager</string>"));
        assert!(plist.contains("<string>--minimized</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));

        let sample = [0xABu8, 0x01, 0xFE, 0x42];
        assert_eq!(decode_hex(&encode_hex(&sample))?, sample);
        Ok(())
    }
}
