//! Low-level HKCU WinInet Internet Settings registry reader, writer, and notification helper.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Scope unsafe_code lint strictly to isolated WinInet registry FFI submodule.
//! - 1.0.0 (2026-12-13): Extract WinInet registry snapshot read/apply helpers from system_proxy_guard.

use sam_core::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};

/// Persisted WinInet Internet Settings snapshot captured prior to modifying the system proxy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemProxySnapshot {
    /// Original `ProxyEnable` DWORD (`0` or `1`).
    pub proxy_enable: u32,
    /// Original `ProxyServer` string when present.
    pub proxy_server: Option<String>,
    /// Original `ProxyOverride` bypass list when present.
    pub proxy_override: Option<String>,
}

/// Reads the current HKCU WinInet proxy settings on Windows.
pub fn read_wininet_snapshot() -> SamResult<SystemProxySnapshot> {
    #[cfg(windows)]
    {
        win_reg::read_snapshot()
    }
    #[cfg(not(windows))]
    {
        Err(SamError::platform_unsupported(
            "WinInet system proxy is only available on Windows",
        ))
    }
}

/// Applies `snapshot` to HKCU WinInet Internet Settings and broadcasts refresh notifications.
pub fn apply_wininet_snapshot(snapshot: &SystemProxySnapshot) -> SamResult<()> {
    #[cfg(windows)]
    {
        win_reg::apply_snapshot(snapshot)
    }
    #[cfg(not(windows))]
    {
        let _ = snapshot;
        Err(SamError::platform_unsupported(
            "WinInet system proxy is only available on Windows",
        ))
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_reg {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Networking::WinInet::{
        INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ, RegCloseKey,
        RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };

    const INTERNET_SETTINGS_SUBKEY: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";

    struct SafeRegKey(HKEY);
    impl Drop for SafeRegKey {
        fn drop(&mut self) {
            // SAFETY: `SafeRegKey` owns this opened registry handle.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_key(access: u32) -> SamResult<SafeRegKey> {
        let subkey = wide(INTERNET_SETTINGS_SUBKEY);
        let mut hkey: HKEY = core::ptr::null_mut();
        // SAFETY: Opens HKCU Internet Settings key with caller-specified rights.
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
                "RegOpenKeyExW failed for Internet Settings (error {status})"
            )));
        }
        Ok(SafeRegKey(hkey))
    }

    fn read_dword(key: HKEY, name: &str) -> u32 {
        let wname = wide(name);
        let mut val: u32 = 0;
        let mut size = core::mem::size_of::<u32>() as u32;
        let mut kind: u32 = 0;
        // SAFETY: `val` is a valid 4-byte buffer.
        let status = unsafe {
            RegQueryValueExW(
                key,
                wname.as_ptr(),
                core::ptr::null_mut(),
                &mut kind,
                core::ptr::from_mut(&mut val).cast(),
                &mut size,
            )
        };
        if status == 0 && kind == REG_DWORD { val } else { 0 }
    }

    fn read_string(key: HKEY, name: &str) -> Option<String> {
        let wname = wide(name);
        let mut size: u32 = 0;
        let mut kind: u32 = 0;
        // SAFETY: First call queries required byte length.
        let status = unsafe {
            RegQueryValueExW(
                key,
                wname.as_ptr(),
                core::ptr::null_mut(),
                &mut kind,
                core::ptr::null_mut(),
                &mut size,
            )
        };
        if status != 0 || kind != REG_SZ || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        // SAFETY: `buf` holds at least `size` writable bytes.
        let status2 = unsafe {
            RegQueryValueExW(
                key,
                wname.as_ptr(),
                core::ptr::null_mut(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status2 != 0 {
            return None;
        }
        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(OsString::from_wide(&buf[..nul]).to_string_lossy().into_owned())
    }

    pub fn read_snapshot() -> SamResult<SystemProxySnapshot> {
        let key = open_key(KEY_READ)?;
        Ok(SystemProxySnapshot {
            proxy_enable: read_dword(key.0, "ProxyEnable"),
            proxy_server: read_string(key.0, "ProxyServer"),
            proxy_override: read_string(key.0, "ProxyOverride"),
        })
    }

    pub fn apply_snapshot(snapshot: &SystemProxySnapshot) -> SamResult<()> {
        let key = open_key(KEY_WRITE)?;
        let enable_name = wide("ProxyEnable");
        let enable_val = snapshot.proxy_enable;
        // SAFETY: Writes 4-byte REG_DWORD into HKCU Internet Settings.
        let st = unsafe {
            RegSetValueExW(
                key.0,
                enable_name.as_ptr(),
                0,
                REG_DWORD,
                core::ptr::from_ref(&enable_val).cast(),
                core::mem::size_of::<u32>() as u32,
            )
        };
        if st != 0 {
            return Err(SamError::storage_io(format!(
                "Failed writing ProxyEnable (error {st})"
            )));
        }

        write_or_delete_sz(key.0, "ProxyServer", snapshot.proxy_server.as_deref())?;
        write_or_delete_sz(key.0, "ProxyOverride", snapshot.proxy_override.as_deref())?;

        // Notify WinInet consumers immediately so changes take effect without restarting browsers.
        // SAFETY: Standard global WinInet notification calls with null handle and zero buffer.
        unsafe {
            InternetSetOptionW(
                core::ptr::null_mut(),
                INTERNET_OPTION_SETTINGS_CHANGED,
                core::ptr::null(),
                0,
            );
            InternetSetOptionW(core::ptr::null_mut(), INTERNET_OPTION_REFRESH, core::ptr::null(), 0);
        }
        Ok(())
    }

    fn write_or_delete_sz(key: HKEY, name: &str, value: Option<&str>) -> SamResult<()> {
        let wname = wide(name);
        match value {
            Some(v) => {
                let wval = wide(v);
                // SAFETY: `wval` is NUL-terminated UTF-16 slice.
                let st = unsafe {
                    RegSetValueExW(
                        key,
                        wname.as_ptr(),
                        0,
                        REG_SZ,
                        wval.as_ptr().cast(),
                        (wval.len() * 2) as u32,
                    )
                };
                if st != 0 {
                    return Err(SamError::storage_io(format!(
                        "Failed writing {name} (error {st})"
                    )));
                }
            }
            None => {
                // SAFETY: Removing optional registry value; ignoring ERROR_FILE_NOT_FOUND.
                unsafe {
                    RegDeleteValueW(key, wname.as_ptr());
                }
            }
        }
        Ok(())
    }
}
