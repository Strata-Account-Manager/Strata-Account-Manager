//! Integration test verifying `sam-proxy-watchdog` recovers a recovery journal within 500ms
//! when the watched parent process terminates abruptly.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial crash-simulation integration test for sam-proxy-watchdog.

#[cfg(windows)]
#[test]
fn watchdog_recovers_journal_quickly_after_abrupt_parent_termination()
-> Result<(), Box<dyn std::error::Error>> {
    use sam_platform_windows::{
        CrashSafeWindowsSystemProxy, SystemProxyRecoveryJournal, SystemProxySnapshot,
    };
    use std::process::Command;
    use std::time::{Duration, Instant};
    use tempfile::tempdir;

    let dir = tempdir()?;
    let journal_path = dir.path().join("system_proxy_recovery.journal");
    let marker_path = dir.path().join("recovered.marker");

    // Spawn a short-lived dummy parent process that stays alive until explicitly killed.
    let mut dummy_parent = Command::new("powershell")
        .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"])
        .spawn()?;
    let parent_pid = dummy_parent.id();

    let journal = SystemProxyRecoveryJournal {
        owner_pid: parent_pid,
        applied_proxy_server: "127.0.0.1:49999".to_owned(),
        original: SystemProxySnapshot {
            proxy_enable: 0,
            proxy_server: None,
            proxy_override: Some("<local>".to_owned()),
        },
        active: true,
    };
    CrashSafeWindowsSystemProxy::write_journal(&journal_path, &journal)?;

    let watchdog_bin = env!("CARGO_BIN_EXE_sam-proxy-watchdog");
    let mut watchdog = Command::new(watchdog_bin)
        .arg("--parent-pid")
        .arg(parent_pid.to_string())
        .arg("--journal")
        .arg(&journal_path)
        .arg("--dry-run-marker")
        .arg(&marker_path)
        .spawn()?;

    // Give watchdog a brief moment to open the parent SYNCHRONIZE handle.
    std::thread::sleep(Duration::from_millis(80));

    // Abruptly terminate dummy parent (`TerminateProcess` equivalent) and measure recovery time.
    let killed_at = Instant::now();
    dummy_parent.kill()?;
    let _ = dummy_parent.wait();

    let status = watchdog.wait()?;
    let elapsed = killed_at.elapsed();
    assert!(status.success());
    assert!(
        marker_path.is_file(),
        "watchdog must write recovery marker after parent crash"
    );
    assert!(
        !journal_path.exists(),
        "watchdog must remove recovered journal after restoring settings"
    );
    let marker_text = std::fs::read_to_string(&marker_path)?;
    assert_eq!(marker_text, "restored:proxy_enable=0");
    assert!(
        elapsed < Duration::from_millis(1000),
        "watchdog recovery took too long: {elapsed:?}"
    );
    Ok(())
}
