//! Standalone crash-recovery watchdog binary for opt-in Windows System Proxy sessions.
//!
//! Waits on the parent process kernel handle with 0% CPU usage and restores the original
//! WinInet proxy settings from `system_proxy_recovery.journal` if the parent terminates
//! without clearing the journal cleanly.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Use PROCESS_SYNCHRONIZE from Win32::System::Threading and scope FFI unsafe lint.
//! - 1.0.0 (2026-12-13): Initial sam-proxy-watchdog executable.

use sam_platform_windows::system_proxy_guard::CrashSafeWindowsSystemProxy;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut parent_pid: Option<u32> = None;
    let mut journal_path: Option<PathBuf> = None;
    let mut dry_run_marker: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--parent-pid" if i + 1 < args.len() => {
                parent_pid = args[i + 1].parse().ok();
                i += 2;
            }
            "--journal" if i + 1 < args.len() => {
                journal_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--dry-run-marker" if i + 1 < args.len() => {
                dry_run_marker = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => i += 1,
        }
    }

    let (Some(pid), Some(journal)) = (parent_pid, journal_path) else {
        eprintln!("Usage: sam-proxy-watchdog --parent-pid <PID> --journal <PATH>");
        std::process::exit(2);
    };

    wait_for_parent_exit(pid);

    if let Ok(mut record) = CrashSafeWindowsSystemProxy::read_journal(&journal)
        && record.active
    {
        if let Some(marker) = dry_run_marker {
            let _ = std::fs::write(
                marker,
                format!("restored:proxy_enable={}", record.original.proxy_enable),
            );
        } else {
            let _ = CrashSafeWindowsSystemProxy::apply_wininet_snapshot(&record.original);
        }
        record.active = false;
        let _ = CrashSafeWindowsSystemProxy::write_journal(&journal, &record);
        let _ = std::fs::remove_file(&journal);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn wait_for_parent_exit(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    // SAFETY: Opens parent process strictly with `PROCESS_SYNCHRONIZE` right to await process exit.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return;
    }
    // SAFETY: Blocks until the parent process handle becomes signaled (terminated), then closes handle.
    unsafe {
        WaitForSingleObject(handle, INFINITE);
        CloseHandle(handle);
    }
}

#[cfg(not(windows))]
fn wait_for_parent_exit(_pid: u32) {}
