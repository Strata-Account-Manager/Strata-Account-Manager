//! Native Windows deep-link protocol launcher and host computer name detector.
//!
//! Dispatches `roblox-player:` and `roblox://` URIs via Win32 `ShellExecuteW` fallback when no
//! explicit executable binary is found (for example Microsoft Store Roblox or ShareLink fallback),
//! and reads the native Windows `COMPUTERNAME`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial WindowsDeepLinkLauncher and detect_windows_device_name.

use sam_core::error::{SamError, SamResult};

/// Detects the default Windows host device name via `COMPUTERNAME`.
pub fn detect_windows_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .map(|s| s.trim().chars().take(48).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SAM-Windows".to_owned())
}

/// Opens a `roblox-player:`, `roblox://`, or `https://` URI using the registered Windows shell handler.
#[cfg(target_os = "windows")]
pub fn open_windows_protocol_uri(uri: &str) -> SamResult<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return Err(SamError::invalid_input("Protocol URI must not be empty"));
    }

    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = OsStr::new(trimmed).encode_wide().chain(Some(0)).collect();

    // SAFETY: `verb` and `target` are valid NUL-terminated UTF-16 slices live across the call,
    // and optional window/parameter/directory pointers are passed as null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (result as isize) <= 32 {
        return Err(SamError::process_launch(format!(
            "Windows ShellExecuteW failed opening URI (code {})",
            result as isize
        )));
    }
    Ok(())
}

/// Non-Windows stub returning `platform_unsupported`.
#[cfg(not(target_os = "windows"))]
pub fn open_windows_protocol_uri(_uri: &str) -> SamResult<()> {
    Err(SamError::platform_unsupported(
        "open_windows_protocol_uri is only available on Windows",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_non_empty_windows_device_name() {
        let name = detect_windows_device_name();
        assert!(!name.trim().is_empty());
        assert!(name.len() <= 48);
    }
}
