//! Non-blocking Roblox FLog tail watcher and Beta Home Menu state machine.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial RobloxLogWatcher matching all 9 FLog lifecycle patterns with typed configuration.

use regex::Regex;
use sam_core::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

/// Typed runtime options for `RobloxLogWatcher`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogWatcherOptions {
    /// Tail polling cadence in milliseconds (default `250`).
    pub poll_interval_ms: u64,
    /// Automatically emit `CloseBetaHomeMenu` when client returns to the desktop app home.
    pub close_beta_home_menu: bool,
    /// Emit `ExitIfNoConnection` if the client disconnects and does not reconnect.
    pub exit_if_no_connection: bool,
    /// Optional minimum healthy working set threshold in megabytes (`0` = disabled).
    pub low_memory_threshold_mb: u64,
}

impl Default for LogWatcherOptions {
    fn default() -> Self {
        Self {
            poll_interval_ms: 250,
            close_beta_home_menu: true,
            exit_if_no_connection: true,
            low_memory_threshold_mb: 0,
        }
    }
}

/// Lifecycle phase tracked by `LogWatcherStateMachine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientLifecycleState {
    /// Initial state before `DataModelInit` has been observed.
    Starting,
    /// Client initialized an active game DataModel.
    InGame,
    /// Client paused or stopped the active game session.
    PausedOrStopped,
    /// Client returned to the Roblox Beta Desktop Home Menu.
    ReturnedToHomeMenu,
    /// Client sent a disconnect or lost connection.
    Disconnected,
}

/// Concrete watcher action triggered by observed FLog lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum WatcherSignal {
    /// Active game server join observed.
    JoinedGame {
        /// Detected server job ID when available.
        job_id: Option<String>,
    },
    /// State machine confirmed `Init -> Pause/Stop -> ReturnToApp`; close Beta Home Menu.
    CloseBetaHomeMenu,
    /// Client sent disconnect / lost network connection.
    DisconnectDetected {
        /// Matching diagnostic summary.
        reason: String,
    },
    /// Client memory fell below configured threshold.
    LowMemoryDetected {
        /// Observed memory in megabytes.
        memory_mb: u64,
    },
}

struct FLogPatterns {
    dm_init: Regex,
    dm_stop: Regex,
    dm_pause: Regex,
    return_to_app_1: Regex,
    return_to_app_2: Regex,
    joining_game: Regex,
    sending_disconnect: Regex,
    connection_lost: Regex,
    job_id: Regex,
}

fn patterns() -> &'static FLogPatterns {
    static PATTERNS: OnceLock<FLogPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let compile = |expr: &str| match Regex::new(expr) {
            Ok(re) => re,
            Err(_) => unreachable!("static FLog regex must be valid"),
        };
        FLogPatterns {
            dm_init: compile(r"DataModel.*(?:init|Initialize|startDataModel)"),
            dm_stop: compile(r"DataModel.*(?:Stop|shutdown|closeDataModel)"),
            dm_pause: compile(r"DataModel.*(?:Pause|LeaveGame|leaveGame)"),
            return_to_app_1: compile(r"ReturnToApp|returnToLuaApp|SwitchToAppShell"),
            return_to_app_2: compile(r"RobloxAppShell|UniversalApp.*(?:visible|Foreground)"),
            joining_game: compile(r"Joining game '([0-9a-fA-F-]+)'"),
            sending_disconnect: compile(r"Sending disconnect with reason"),
            connection_lost: compile(r"Connection lost|Lost connection to the game server"),
            job_id: compile(r"place\s+\d+.*job\s+([0-9a-fA-F-]+)"),
        }
    })
}

/// Pure state machine consuming FLog lines and emitting lifecycle signals.
#[derive(Debug, Clone)]
pub struct LogWatcherStateMachine {
    options: LogWatcherOptions,
    state: ClientLifecycleState,
    saw_data_model_init: bool,
    saw_pause_or_stop: bool,
}

impl LogWatcherStateMachine {
    /// Creates a new state machine using `options`.
    pub fn new(options: LogWatcherOptions) -> Self {
        Self {
            options,
            state: ClientLifecycleState::Starting,
            saw_data_model_init: false,
            saw_pause_or_stop: false,
        }
    }

    /// Returns the current tracked lifecycle state.
    pub const fn state(&self) -> ClientLifecycleState {
        self.state
    }

    /// Processes a single log line and returns any triggered `WatcherSignal`.
    pub fn process_line(&mut self, line: &str) -> Option<WatcherSignal> {
        let p = patterns();

        if let Some(caps) = p.joining_game.captures(line) {
            self.saw_data_model_init = true;
            self.saw_pause_or_stop = false;
            self.state = ClientLifecycleState::InGame;
            return Some(WatcherSignal::JoinedGame {
                job_id: caps.get(1).map(|m| m.as_str().to_owned()),
            });
        }

        if let Some(caps) = p.job_id.captures(line) {
            self.saw_data_model_init = true;
            self.state = ClientLifecycleState::InGame;
            return Some(WatcherSignal::JoinedGame {
                job_id: caps.get(1).map(|m| m.as_str().to_owned()),
            });
        }

        if p.dm_init.is_match(line) {
            self.saw_data_model_init = true;
            self.saw_pause_or_stop = false;
            self.state = ClientLifecycleState::InGame;
            return None;
        }

        if p.dm_pause.is_match(line) || p.dm_stop.is_match(line) {
            self.saw_pause_or_stop = true;
            self.state = ClientLifecycleState::PausedOrStopped;
            return None;
        }

        if p.return_to_app_1.is_match(line) || p.return_to_app_2.is_match(line) {
            self.state = ClientLifecycleState::ReturnedToHomeMenu;
            if self.options.close_beta_home_menu
                && self.saw_data_model_init
                && self.saw_pause_or_stop
            {
                return Some(WatcherSignal::CloseBetaHomeMenu);
            }
            return None;
        }

        if p.sending_disconnect.is_match(line) || p.connection_lost.is_match(line) {
            self.state = ClientLifecycleState::Disconnected;
            if self.options.exit_if_no_connection {
                return Some(WatcherSignal::DisconnectDetected {
                    reason: "Client disconnected from game server".to_owned(),
                });
            }
        }

        None
    }

    /// Evaluates current process working set memory against `low_memory_threshold_mb`.
    pub fn evaluate_memory(&self, memory_mb: u64) -> Option<WatcherSignal> {
        if self.options.low_memory_threshold_mb > 0
            && memory_mb < self.options.low_memory_threshold_mb
        {
            Some(WatcherSignal::LowMemoryDetected { memory_mb })
        } else {
            None
        }
    }
}

/// Async file-tail watcher reading an open Roblox FLog without blocking the writer.
pub struct RobloxLogWatcher {
    log_path: PathBuf,
    options: LogWatcherOptions,
}

impl RobloxLogWatcher {
    /// Creates a new watcher for `log_path`.
    pub fn new(log_path: impl Into<PathBuf>, options: LogWatcherOptions) -> Self {
        Self {
            log_path: log_path.into(),
            options,
        }
    }

    /// Continuously tails `log_path` until `cancel` is triggered, pushing signals to `tx`.
    pub async fn run(
        &self,
        cancel: CancellationToken,
        tx: mpsc::Sender<WatcherSignal>,
    ) -> SamResult<ClientLifecycleState> {
        let mut machine = LogWatcherStateMachine::new(self.options.clone());
        let mut offset: u64 = 0;
        let interval = Duration::from_millis(self.options.poll_interval_ms.clamp(25, 5_000));

        loop {
            if let Ok(chunk) = read_shared_chunk(&self.log_path, &mut offset) {
                for line in chunk.lines() {
                    if let Some(signal) = machine.process_line(line) {
                        let _ = tx.send(signal).await;
                    }
                }
            }

            tokio::select! {
                () = cancel.cancelled() => return Ok(machine.state()),
                () = tokio::time::sleep(interval) => {}
            }
        }
    }
}

fn read_shared_chunk(path: &Path, offset: &mut u64) -> SamResult<String> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE = 0x7
        opts.share_mode(0x7);
    }
    let mut file = opts
        .open(path)
        .map_err(|err| SamError::storage_io(format!("Failed opening log file: {err}")))?;
    let len = file.metadata()?.len();
    if len <= *offset {
        return Ok(String::new());
    }
    file.seek(SeekFrom::Start(*offset))?;
    let mut bytes = Vec::with_capacity((len - *offset) as usize);
    file.read_to_end(&mut bytes)?;
    *offset = len;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    #[tokio::test]
    async fn detects_init_pause_return_to_app_and_triggers_close_beta_home_menu()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let log_path = dir.path().join("0.650_Player_last.log");
        let mut writer = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;

        let watcher = RobloxLogWatcher::new(
            &log_path,
            LogWatcherOptions {
                poll_interval_ms: 25,
                close_beta_home_menu: true,
                exit_if_no_connection: true,
                low_memory_threshold_mb: 120,
            },
        );
        let cancel = CancellationToken::new();
        let (tx, mut rx) = mpsc::channel(8);

        let task_cancel = cancel.clone();
        let handle = tokio::spawn(async move { watcher.run(task_cancel, tx).await });

        writeln!(
            writer,
            "2026-12-13T10:00:00Z [FLog::Output] Joining game '11112222-3333-4444-5555-666677778888'"
        )?;
        writeln!(writer, "2026-12-13T10:00:01Z [FLog::DataModel] DataModel::Pause")?;
        writeln!(writer, "2026-12-13T10:00:02Z [FLog::App] ReturnToApp triggered")?;
        writer.flush()?;

        let first = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await?
            .ok_or("missing JoinedGame signal")?;
        assert!(matches!(first, WatcherSignal::JoinedGame { .. }));

        let second = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await?
            .ok_or("missing CloseBetaHomeMenu signal")?;
        assert_eq!(second, WatcherSignal::CloseBetaHomeMenu);

        cancel.cancel();
        let final_state = handle.await??;
        assert_eq!(final_state, ClientLifecycleState::ReturnedToHomeMenu);
        Ok(())
    }
}
