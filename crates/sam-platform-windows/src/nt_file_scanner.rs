//! Pure-Rust Windows NT open disk file handle scanner (`GetFinalPathNameByHandleW`).
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Scope unsafe_code lint strictly to isolated Win32 NT file scanner submodule.
//! - 1.0.0 (2026-12-13): Extract NT open disk file discovery from nt_handle_closer.

use sam_core::error::SamResult;
use std::path::PathBuf;

/// Lists open regular disk files in `target_pid` whose path ends with `suffix_needle`.
pub fn find_open_disk_files(target_pid: u32, suffix_needle: &str) -> SamResult<Vec<PathBuf>> {
    #[cfg(windows)]
    {
        win_scan::find_open_disk_files(target_pid, suffix_needle)
    }
    #[cfg(not(windows))]
    {
        let _ = (target_pid, suffix_needle);
        Err(sam_core::error::SamError::platform_unsupported(
            "NT open-file inspection is only supported on Windows",
        ))
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_scan {
    use super::*;
    use crate::nt_handle_closer::{SafeWinHandle, list_process_handle_values};
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_TYPE_DISK, GetFileType, GetFinalPathNameByHandleW,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE,
    };

    pub fn find_open_disk_files(target_pid: u32, suffix_needle: &str) -> SamResult<Vec<PathBuf>> {
        let handle_values = list_process_handle_values(target_pid)?;
        if handle_values.is_empty() {
            return Ok(Vec::new());
        }

        // SAFETY: Opening process with `PROCESS_DUP_HANDLE` allows duplicating handles for inspection.
        let proc_raw = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, target_pid) };
        let Some(proc_handle) = SafeWinHandle::new(proc_raw) else {
            return Ok(Vec::new());
        };
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle.
        let current_proc = unsafe { GetCurrentProcess() };
        let suffix_lower = suffix_needle.to_ascii_lowercase();
        let mut matches = Vec::new();

        for raw_val in handle_values {
            let mut dup_raw: HANDLE = core::ptr::null_mut();
            // SAFETY: Duplicates handle into current process to resolve final disk path.
            let ok = unsafe {
                DuplicateHandle(
                    proc_handle.as_raw(),
                    raw_val as HANDLE,
                    current_proc,
                    &mut dup_raw,
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS,
                )
            };
            if ok == 0 {
                continue;
            }
            let Some(dup_guard) = SafeWinHandle::new(dup_raw) else {
                continue;
            };

            // Only query `GetFinalPathNameByHandleW` on regular disk files (never blocks on pipes).
            // SAFETY: `dup_guard` owns a valid duplicated kernel handle.
            if unsafe { GetFileType(dup_guard.as_raw()) } != FILE_TYPE_DISK {
                continue;
            }

            let mut path_buf = vec![0u16; 1024];
            // SAFETY: `path_buf` has 1024 writable UTF-16 code units.
            let len = unsafe {
                GetFinalPathNameByHandleW(
                    dup_guard.as_raw(),
                    path_buf.as_mut_ptr(),
                    path_buf.len() as u32,
                    0,
                )
            } as usize;
            if len == 0 || len >= path_buf.len() {
                continue;
            }
            let raw_path = OsString::from_wide(&path_buf[..len])
                .to_string_lossy()
                .into_owned();
            let normalized = raw_path.strip_prefix(r"\\?\").unwrap_or(&raw_path);
            if normalized.to_ascii_lowercase().ends_with(&suffix_lower) {
                matches.push(PathBuf::from(normalized));
            }
        }

        Ok(matches)
    }
}
