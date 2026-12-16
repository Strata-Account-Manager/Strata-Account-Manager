//! Windows Registry detector for the registered `roblox-player:` URI protocol handler.
//!
//! Reads `HKCU\Software\Classes\roblox-player\shell\open\command` (falling back to
//! `HKCR\roblox-player\shell\open\command`) so `SAM` accurately identifies Bloxstrap,
//! Fishstrap, Official Roblox Launcher, or a custom bootstrapper.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Extract Windows executable basename by splitting on both `\` and `/` so cross-platform tests pass identically on Unix and Windows.
//! - 1.0.0 (2026-12-16): Initial WindowsProtocolHandlerInfo detector and pure-Rust command classifier.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Known categories of registered `roblox-player:` Windows protocol handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowsProtocolHandlerKind {
    /// Bloxstrap bootstrapper (`Bloxstrap.exe`).
    Bloxstrap,
    /// Fishstrap bootstrapper (`Fishstrap.exe`).
    Fishstrap,
    /// Official Roblox Player / Launcher (`RobloxPlayerBeta.exe` / `RobloxPlayerLauncher.exe`).
    OfficialRoblox,
    /// Any other custom registered executable handling `roblox-player:`.
    Custom,
    /// No `roblox-player:` protocol handler was found in Windows Registry.
    Unregistered,
}

/// Resolved metadata describing the active Windows `roblox-player:` shell handler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsProtocolHandlerInfo {
    /// Detected bootstrapper category.
    pub kind: WindowsProtocolHandlerKind,
    /// Human-readable English label for Settings and audit logs.
    pub display_name: String,
    /// Compact channel slug embedded in `LaunchedSessionHandle::channel_label`.
    pub channel_slug: String,
    /// Extracted executable path when available.
    pub executable_path: Option<PathBuf>,
    /// Raw registry command line (contains no user credentials).
    pub raw_command: String,
}

/// Queries the Windows Registry for the active `roblox-player:` shell open command.
pub fn detect_windows_protocol_handler() -> WindowsProtocolHandlerInfo {
    #[cfg(windows)]
    {
        if let Some(cmd) = win_reg::read_protocol_open_command() {
            return classify_protocol_command(&cmd);
        }
    }
    WindowsProtocolHandlerInfo {
        kind: WindowsProtocolHandlerKind::Unregistered,
        display_name: "Not Registered".to_owned(),
        channel_slug: "windows_protocol_uri".to_owned(),
        executable_path: None,
        raw_command: String::new(),
    }
}

/// Classifies a raw Windows `shell\open\command` registry string deterministically.
pub fn classify_protocol_command(raw_command: &str) -> WindowsProtocolHandlerInfo {
    let trimmed = raw_command.trim();
    if trimmed.is_empty() {
        return WindowsProtocolHandlerInfo {
            kind: WindowsProtocolHandlerKind::Unregistered,
            display_name: "Not Registered".to_owned(),
            channel_slug: "windows_protocol_uri".to_owned(),
            executable_path: None,
            raw_command: String::new(),
        };
    }

    let exe = extract_executable_path(trimmed);
    let probe = exe
        .as_ref()
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| trimmed.to_ascii_lowercase());

    if probe.contains("fishstrap") {
        WindowsProtocolHandlerInfo {
            kind: WindowsProtocolHandlerKind::Fishstrap,
            display_name: "Fishstrap".to_owned(),
            channel_slug: "fishstrap_protocol".to_owned(),
            executable_path: exe,
            raw_command: trimmed.to_owned(),
        }
    } else if probe.contains("bloxstrap") {
        WindowsProtocolHandlerInfo {
            kind: WindowsProtocolHandlerKind::Bloxstrap,
            display_name: "Bloxstrap".to_owned(),
            channel_slug: "bloxstrap_protocol".to_owned(),
            executable_path: exe,
            raw_command: trimmed.to_owned(),
        }
    } else if probe.contains("robloxplayer") || probe.contains("\\roblox\\") {
        WindowsProtocolHandlerInfo {
            kind: WindowsProtocolHandlerKind::OfficialRoblox,
            display_name: "Official Roblox Player".to_owned(),
            channel_slug: "official_roblox_protocol".to_owned(),
            executable_path: exe,
            raw_command: trimmed.to_owned(),
        }
    } else {
        let exe_label = exe
            .as_ref()
            .and_then(|p| p.to_str())
            .and_then(|s| s.rsplit(['\\', '/']).find(|seg| !seg.is_empty()))
            .map(|n| format!("Custom ({n})"))
            .unwrap_or_else(|| "Custom Protocol Handler".to_owned());
        WindowsProtocolHandlerInfo {
            kind: WindowsProtocolHandlerKind::Custom,
            display_name: exe_label,
            channel_slug: "custom_protocol".to_owned(),
            executable_path: exe,
            raw_command: trimmed.to_owned(),
        }
    }
}

/// Extracts the leading executable path from a Windows registry command string.
fn extract_executable_path(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let candidate = rest[..end].trim();
        return (!candidate.is_empty()).then(|| PathBuf::from(candidate));
    }
    let first = trimmed.split_whitespace().next()?.trim();
    (!first.is_empty()).then(|| PathBuf::from(first))
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_reg {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW,
    };

    struct SafeRegKey(HKEY);
    impl Drop for SafeRegKey {
        fn drop(&mut self) {
            // SAFETY: `SafeRegKey` exclusively owns the opened Windows registry handle.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn query_default_string(root: HKEY, subkey: &str) -> Option<String> {
        let wsub = wide(subkey);
        let mut hkey: HKEY = core::ptr::null_mut();
        // SAFETY: Read-only registry open on valid NUL-terminated UTF-16 subkey.
        let open_status = unsafe { RegOpenKeyExW(root, wsub.as_ptr(), 0, KEY_READ, &mut hkey) };
        if open_status != 0 || hkey.is_null() {
            return None;
        }
        let guard = SafeRegKey(hkey);

        let mut kind: u32 = 0;
        let mut byte_len: u32 = 0;
        // SAFETY: Queries default value (`lpValueName == NULL`) length before allocating buffer.
        let probe = unsafe {
            RegQueryValueExW(
                guard.0,
                core::ptr::null(),
                core::ptr::null_mut(),
                &mut kind,
                core::ptr::null_mut(),
                &mut byte_len,
            )
        };
        if probe != 0 || byte_len == 0 || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
            return None;
        }

        let u16_count = (byte_len as usize).div_ceil(2);
        let mut buf: Vec<u16> = vec![0u16; u16_count];
        let mut actual_bytes = (buf.len() * 2) as u32;
        // SAFETY: `buf` is valid writable UTF-16 storage sized for `actual_bytes`.
        let read_status = unsafe {
            RegQueryValueExW(
                guard.0,
                core::ptr::null(),
                core::ptr::null_mut(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut actual_bytes,
            )
        };
        if read_status != 0 {
            return None;
        }
        let used_u16 = (actual_bytes as usize / 2).min(buf.len());
        let nul_pos = buf[..used_u16]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(used_u16);
        let text = String::from_utf16_lossy(&buf[..nul_pos]).trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    pub fn read_protocol_open_command() -> Option<String> {
        query_default_string(
            HKEY_CURRENT_USER,
            r"Software\Classes\roblox-player\shell\open\command",
        )
        .or_else(|| query_default_string(HKEY_CLASSES_ROOT, r"roblox-player\shell\open\command"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_bloxstrap_fishstrap_official_and_custom_handlers() {
        let blox = classify_protocol_command(
            r#""C:\Users\Alex\AppData\Local\Bloxstrap\Bloxstrap.exe" -player "%1""#,
        );
        assert_eq!(blox.kind, WindowsProtocolHandlerKind::Bloxstrap);
        assert_eq!(blox.channel_slug, "bloxstrap_protocol");
        assert_eq!(
            blox.executable_path,
            Some(PathBuf::from(
                r"C:\Users\Alex\AppData\Local\Bloxstrap\Bloxstrap.exe"
            ))
        );

        let fish = classify_protocol_command(
            r#""C:\Users\Alex\AppData\Local\Fishstrap\Fishstrap.exe" -player "%1""#,
        );
        assert_eq!(fish.kind, WindowsProtocolHandlerKind::Fishstrap);
        assert_eq!(fish.channel_slug, "fishstrap_protocol");

        let official = classify_protocol_command(
            r#""C:\Users\Alex\AppData\Local\Roblox\Versions\version-abc123\RobloxPlayerBeta.exe" %1"#,
        );
        assert_eq!(official.kind, WindowsProtocolHandlerKind::OfficialRoblox);
        assert_eq!(official.channel_slug, "official_roblox_protocol");

        let custom = classify_protocol_command(r#""D:\Launchers\Voidstrap.exe" "%1""#);
        assert_eq!(custom.kind, WindowsProtocolHandlerKind::Custom);
        assert_eq!(custom.display_name, "Custom (Voidstrap.exe)");

        let empty = classify_protocol_command("   ");
        assert_eq!(empty.kind, WindowsProtocolHandlerKind::Unregistered);
    }
}
