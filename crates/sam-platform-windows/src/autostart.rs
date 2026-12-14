//! Native Windows `Start with Windows` registry manager (`HKCU\...\CurrentVersion\Run`).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial WindowsAutoStartManager reading, enabling, and removing HKCU Run startup entry.

use sam_core::error::{SamError, SamResult};
use std::path::Path;

/// Default registry value name registered under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub const AUTOSTART_VALUE_NAME: &str = "StrataAccountManager";

/// Manages the current user's Windows startup entry without requiring administrator privileges.
pub struct WindowsAutoStartManager;

impl WindowsAutoStartManager {
    /// Builds the quoted startup command line (`"C:\path\strata-account-manager.exe" [--minimized]`).
    pub fn format_command(exe_path: &Path, start_minimized: bool) -> String {
        let base = format!("\"{}\"", exe_path.display());
        if start_minimized {
            format!("{base} --minimized")
        } else {
            base
        }
    }

    /// Returns true if the `StrataAccountManager` startup value is currently registered in HKCU Run.
    pub fn is_enabled() -> SamResult<bool> {
        #[cfg(windows)]
        {
            win_run::is_registered(AUTOSTART_VALUE_NAME)
        }
        #[cfg(not(windows))]
        {
            Ok(false)
        }
    }

    /// Enables or disables `Start with Windows` for `exe_path`.
    pub fn set_enabled(enabled: bool, exe_path: &Path, start_minimized: bool) -> SamResult<bool> {
        #[cfg(windows)]
        {
            if enabled {
                let cmd = Self::format_command(exe_path, start_minimized);
                win_run::write_value(AUTOSTART_VALUE_NAME, &cmd)?;
                Ok(true)
            } else {
                win_run::delete_value(AUTOSTART_VALUE_NAME)?;
                Ok(false)
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (enabled, exe_path, start_minimized);
            Err(SamError::platform_unsupported(
                "Windows startup registry is only available on Windows",
            ))
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_run {
    use super::*;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

    struct SafeRegKey(HKEY);
    impl Drop for SafeRegKey {
        fn drop(&mut self) {
            // SAFETY: `SafeRegKey` exclusively owns the opened HKCU registry handle.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_run_key(access: u32) -> SamResult<SafeRegKey> {
        let subkey = wide(RUN_SUBKEY);
        let mut hkey: HKEY = core::ptr::null_mut();
        // SAFETY: Opens HKCU\Software\Microsoft\Windows\CurrentVersion\Run with requested access.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                access,
                &mut hkey,
            )
        };
        if status != 0 || hkey.is_null() {
            return Err(SamError::storage_io(format!(
                "Failed opening HKCU Run registry key (error {status})"
            )));
        }
        Ok(SafeRegKey(hkey))
    }

    pub fn is_registered(value_name: &str) -> SamResult<bool> {
        let key = open_run_key(KEY_READ)?;
        let wname = wide(value_name);
        let mut kind: u32 = 0;
        let mut size: u32 = 0;
        // SAFETY: Queries presence and size of named value without reading buffer.
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                wname.as_ptr(),
                core::ptr::null_mut(),
                &mut kind,
                core::ptr::null_mut(),
                &mut size,
            )
        };
        Ok(status == 0 && kind == REG_SZ && size > 0)
    }

    pub fn write_value(value_name: &str, command: &str) -> SamResult<()> {
        let key = open_run_key(KEY_WRITE)?;
        let wname = wide(value_name);
        let wcmd = wide(command);
        // SAFETY: Writes NUL-terminated UTF-16 REG_SZ value into HKCU Run.
        let status = unsafe {
            RegSetValueExW(
                key.0,
                wname.as_ptr(),
                0,
                REG_SZ,
                wcmd.as_ptr().cast(),
                (wcmd.len() * 2) as u32,
            )
        };
        if status != 0 {
            return Err(SamError::storage_io(format!(
                "Failed writing HKCU Run startup entry (error {status})"
            )));
        }
        Ok(())
    }

    pub fn delete_value(value_name: &str) -> SamResult<()> {
        let key = open_run_key(KEY_WRITE)?;
        let wname = wide(value_name);
        // SAFETY: Removes named value if present; error 2 (not found) is treated as already disabled.
        let status = unsafe { RegDeleteValueW(key.0, wname.as_ptr()) };
        if status != 0 && status != 2 {
            return Err(SamError::storage_io(format!(
                "Failed removing HKCU Run startup entry (error {status})"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn formats_quoted_startup_commands_accurately() {
        let exe = PathBuf::from(r"C:\Program Files\SAM\strata-account-manager.exe");
        assert_eq!(
            WindowsAutoStartManager::format_command(&exe, false),
            r#""C:\Program Files\SAM\strata-account-manager.exe""#
        );
        assert_eq!(
            WindowsAutoStartManager::format_command(&exe, true),
            r#""C:\Program Files\SAM\strata-account-manager.exe" --minimized"#
        );
    }
}
