//! Pure-Rust Windows process inspector using `NtQueryInformationProcess` and NT file handles.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-16): Expose lightweight `list_roblox_pids()` (Toolhelp32 snapshot only) for fast singleton event sweeping.
//! - 1.0.3 (2026-12-15): Add explicit kernel-buffer bounds check before reading UNICODE_STRING UTF-16 slice in read_command_line.
//! - 1.0.2 (2026-12-13): Scope unsafe_code lint strictly to isolated Win32 process FFI submodule.
//! - 1.0.1 (2026-12-13): Delegate open log file discovery to nt_file_scanner.
//! - 1.0.0 (2026-12-13): Initial Win32ProcessInspector replacing WMI and external handle tools.

use crate::nt_file_scanner;
#[cfg(windows)]
use crate::nt_handle_closer::SafeWinHandle;
use sam_core::error::{SamError, SamResult};
use sam_core::launcher::RunningSessionInfo;
use std::path::PathBuf;

/// Inspects running Roblox processes, command lines, and open log handles natively on Windows.
pub struct Win32ProcessInspector;

impl Win32ProcessInspector {
    /// Reads the full Unicode command line of `pid` using `NtQueryInformationProcess`.
    pub fn read_command_line(pid: u32) -> SamResult<String> {
        #[cfg(windows)]
        {
            win_proc::read_command_line(pid)
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            Err(SamError::platform_unsupported(
                "Process command line inspection requires Windows",
            ))
        }
    }

    /// Finds open Roblox log files (`_last.log`) held by `pid` via NT File Handles.
    pub fn find_open_log_files(pid: u32) -> SamResult<Vec<PathBuf>> {
        nt_file_scanner::find_open_disk_files(pid, "_last.log")
    }

    /// Extracts `-b <trackerId>` or `browsertrackerid:<trackerId>` from a process command line.
    pub fn extract_browser_tracker_id(command_line: &str) -> Option<String> {
        let lower = command_line.to_ascii_lowercase();
        if let Some(pos) = lower.find("browsertrackerid:") {
            let digits: String = command_line[pos + "browsertrackerid:".len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                return Some(digits);
            }
        }

        let tokens: Vec<&str> = command_line.split_whitespace().collect();
        for pair in tokens.windows(2) {
            if pair[0] == "-b" {
                let candidate = pair[1].trim_matches('"');
                if !candidate.is_empty() && candidate.chars().all(|c| c.is_ascii_digit()) {
                    return Some(candidate.to_owned());
                }
            }
        }
        None
    }

    /// Returns PIDs of all currently running `RobloxPlayerBeta.exe` processes without heavy handle scans.
    pub fn list_roblox_pids() -> SamResult<Vec<u32>> {
        #[cfg(windows)]
        {
            win_proc::find_pids_by_exe_name("RobloxPlayerBeta.exe")
        }
        #[cfg(not(windows))]
        {
            Ok(Vec::new())
        }
    }

    /// Lists running `RobloxPlayerBeta.exe` sessions with extracted tracker IDs and log paths.
    pub fn list_roblox_sessions() -> SamResult<Vec<RunningSessionInfo>> {
        #[cfg(windows)]
        {
            let pids = win_proc::find_pids_by_exe_name("RobloxPlayerBeta.exe")?;
            let mut sessions = Vec::with_capacity(pids.len());
            for pid in pids {
                let cmd = win_proc::read_command_line(pid).ok();
                let tracker = cmd
                    .as_deref()
                    .and_then(Self::extract_browser_tracker_id);
                let log_file_path = Self::find_open_log_files(pid)
                    .ok()
                    .and_then(|mut list| list.pop());
                sessions.push(RunningSessionInfo {
                    pid,
                    browser_tracker_id: tracker,
                    log_file_path,
                    memory_mb: None,
                    window_rect: None,
                });
            }
            Ok(sessions)
        }
        #[cfg(not(windows))]
        {
            Ok(Vec::new())
        }
    }

    /// Gracefully requests closure (`WM_CLOSE`) of any running Roblox process matching `tracker_id`.
    pub fn close_duplicate_tracker_sessions(tracker_id: &str) -> SamResult<usize> {
        #[cfg(windows)]
        {
            let sessions = Self::list_roblox_sessions()?;
            let mut closed = 0usize;
            for session in sessions {
                if session.browser_tracker_id.as_deref() == Some(tracker_id)
                    && win_proc::post_close_to_process_windows(session.pid) > 0
                {
                    closed += 1;
                }
            }
            Ok(closed)
        }
        #[cfg(not(windows))]
        {
            let _ = tracker_id;
            Ok(0)
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_proc {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    };

    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const STATUS_INFO_LENGTH_MISMATCH: NTSTATUS = -1073741820i32;
    const STATUS_BUFFER_TOO_SMALL: NTSTATUS = -1073741789i32;

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(
            process_handle: HANDLE,
            process_information_class: u32,
            process_information: *mut core::ffi::c_void,
            process_information_length: u32,
            return_length: *mut u32,
        ) -> NTSTATUS;
    }

    pub fn read_command_line(pid: u32) -> SamResult<String> {
        // SAFETY: `PROCESS_QUERY_LIMITED_INFORMATION` is a standard read-only process query right.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        let handle = SafeWinHandle::new(raw).ok_or_else(|| {
            SamError::process_launch(format!("Failed to open process {pid} for command line read"))
        })?;

        let mut capacity: usize = 4096;
        let mut buf = vec![0u8; capacity];
        for _ in 0..5 {
            let mut returned: u32 = 0;
            // SAFETY: `buf` is valid writable memory of `capacity` bytes.
            let status = unsafe {
                NtQueryInformationProcess(
                    handle.as_raw(),
                    PROCESS_COMMAND_LINE_INFORMATION,
                    buf.as_mut_ptr().cast(),
                    capacity as u32,
                    &mut returned,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH || status == STATUS_BUFFER_TOO_SMALL {
                capacity = (returned as usize).max(capacity.saturating_mul(2)) + 256;
                buf.resize(capacity, 0);
                continue;
            }
            if status < 0 {
                return Err(SamError::process_launch(format!(
                    "NtQueryInformationProcess(60) failed for PID {pid} with 0x{:08X}",
                    status as u32
                )));
            }
            if buf.len() < core::mem::size_of::<UnicodeString>() {
                return Ok(String::new());
            }
            // SAFETY: `buf` begins with a `UNICODE_STRING` populated by `NtQueryInformationProcess`.
            let ustr = unsafe { &*(buf.as_ptr().cast::<UnicodeString>()) };
            if ustr.buffer.is_null() || ustr.length == 0 {
                return Ok(String::new());
            }
            let u16_len = (ustr.length / 2) as usize;
            let buf_start = buf.as_ptr() as usize;
            let buf_end = buf_start.saturating_add(buf.len());
            let ptr_addr = ustr.buffer as usize;
            let byte_len = u16_len.saturating_mul(2);
            if ptr_addr < buf_start || ptr_addr.saturating_add(byte_len) > buf_end {
                return Ok(String::new());
            }
            // SAFETY: Bounds check above proves `[ustr.buffer .. +byte_len]` lies strictly inside `buf`.
            let slice = unsafe { core::slice::from_raw_parts(ustr.buffer, u16_len) };
            return Ok(OsString::from_wide(slice).to_string_lossy().into_owned());
        }
        Err(SamError::process_launch(
            "NtQueryInformationProcess exceeded buffer resize retries",
        ))
    }

    pub fn find_pids_by_exe_name(target_exe: &str) -> SamResult<Vec<u32>> {
        // SAFETY: `CreateToolhelp32Snapshot` returns a snapshot handle or `INVALID_HANDLE_VALUE`.
        let snap_raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        let snap = SafeWinHandle::new(snap_raw)
            .ok_or_else(|| SamError::process_launch("CreateToolhelp32Snapshot failed"))?;

        let mut entry: PROCESSENTRY32W = unsafe { core::mem::zeroed() };
        entry.dwSize = core::mem::size_of::<PROCESSENTRY32W>() as u32;

        let mut pids = Vec::new();
        // SAFETY: `entry.dwSize` is initialized before calling `Process32FirstW`.
        if unsafe { Process32FirstW(snap.as_raw(), &mut entry) } != 0 {
            loop {
                let nul_pos = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = OsString::from_wide(&entry.szExeFile[..nul_pos])
                    .to_string_lossy()
                    .into_owned();
                if exe_name.eq_ignore_ascii_case(target_exe) {
                    pids.push(entry.th32ProcessID);
                }
                // SAFETY: `entry` remains valid across `Process32NextW` calls.
                if unsafe { Process32NextW(snap.as_raw(), &mut entry) } == 0 {
                    break;
                }
            }
        }
        Ok(pids)
    }

    struct CloseCtx {
        target_pid: u32,
        sent: usize,
    }

    unsafe extern "system" fn enum_close_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points to `CloseCtx` on the stack of `post_close_to_process_windows`.
        let ctx = unsafe { &mut *(lparam as *mut CloseCtx) };
        let mut window_pid: u32 = 0;
        // SAFETY: `GetWindowThreadProcessId` writes to valid stack `window_pid`.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut window_pid);
        }
        if window_pid == ctx.target_pid {
            // SAFETY: Posting `WM_CLOSE` asynchronously requests clean shutdown.
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            ctx.sent += 1;
        }
        1
    }

    pub fn post_close_to_process_windows(pid: u32) -> usize {
        let mut ctx = CloseCtx {
            target_pid: pid,
            sent: 0,
        };
        // SAFETY: `ctx` stays pinned on the stack for the synchronous duration of `EnumWindows`.
        unsafe {
            EnumWindows(Some(enum_close_cb), core::ptr::from_mut(&mut ctx) as LPARAM);
        }
        ctx.sent
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs::File;
    use tempfile::tempdir;

    #[test]
    fn reads_current_process_command_line_and_finds_open_log_handle()
    -> Result<(), Box<dyn std::error::Error>> {
        let pid = std::process::id();
        let cmd = Win32ProcessInspector::read_command_line(pid)?;
        assert!(!cmd.trim().is_empty());

        let parsed = Win32ProcessInspector::extract_browser_tracker_id(
            r#"RobloxPlayerBeta.exe -a https://www.roblox.com -b 998877665544"#,
        );
        assert_eq!(parsed.as_deref(), Some("998877665544"));

        // Open a temporary file ending with `_Player_test_last.log` and confirm NT discovery finds it.
        let dir = tempdir()?;
        let log_path = dir.path().join("0.650.0_Player_test_last.log");
        let _keep_open = File::create(&log_path)?;

        let found = Win32ProcessInspector::find_open_log_files(pid)?;
        assert!(
            found
                .iter()
                .any(|p| p.file_name() == log_path.file_name()),
            "expected NT open-file scanner to find {}",
            log_path.display()
        );
        Ok(())
    }
}
