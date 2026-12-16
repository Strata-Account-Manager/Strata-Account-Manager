//! Ultra-lightweight background sweeper closing `ROBLOX_singletonEvent` handles on newly spawned
//! Windows `RobloxPlayerBeta.exe` processes while Multi-Instance mode is active.
//!
//! Uses a dedicated wakeable sleep loop (`1500ms`) with a `CancellationToken` so it consumes
//! effectively 0% CPU once existing clients are swept and shuts down cleanly without requiring
//! a Tokio reactor at startup.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial WindowsSingletonEventSweeper with 500ms process grace window, 3-attempt cap per PID, and instant CancellationToken stop.

use crate::{Win32MultiInstanceEngine, Win32ProcessInspector};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const SWEEP_POLL_INTERVAL: Duration = Duration::from_millis(1_500);
const NEW_PID_GRACE_WINDOW: Duration = Duration::from_millis(500);
const MAX_SWEEP_ATTEMPTS_PER_PID: u8 = 3;

#[derive(Debug, Clone, Copy)]
struct PidSweepRecord {
    first_seen: Instant,
    attempts: u8,
    done: bool,
}

struct ActiveWorker {
    cancel: CancellationToken,
    wake: Arc<(Mutex<bool>, Condvar)>,
    join: Option<JoinHandle<()>>,
}

/// Manages the lifecycle of the Windows `ROBLOX_singletonEvent` background handle sweeper.
#[derive(Default)]
pub struct WindowsSingletonEventSweeper {
    worker: Mutex<Option<ActiveWorker>>,
}

impl WindowsSingletonEventSweeper {
    /// Creates an idle sweeper (inactive until Multi-Instance is enabled).
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts the background sweeper if not already running.
    pub fn start(&self, engine: Arc<Win32MultiInstanceEngine>) {
        let Ok(mut slot) = self.worker.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }

        let cancel = CancellationToken::new();
        let wake = Arc::new((Mutex::new(false), Condvar::new()));
        let cancel_bg = cancel.clone();
        let wake_bg = Arc::clone(&wake);

        let join = std::thread::Builder::new()
            .name("sam-win-singleton-sweeper".to_owned())
            .spawn(move || run_sweep_loop(engine, cancel_bg, wake_bg))
            .ok();

        if join.is_some() {
            *slot = Some(ActiveWorker { cancel, wake, join });
        }
    }

    /// Signals cancellation and waits cleanly for the background sweeper thread to exit.
    pub fn stop(&self) {
        let taken = self.worker.lock().ok().and_then(|mut s| s.take());
        if let Some(mut active) = taken {
            active.cancel.cancel();
            if let Ok(mut stopped) = active.wake.0.lock() {
                *stopped = true;
                active.wake.1.notify_all();
            }
            if let Some(handle) = active.join.take() {
                let _ = handle.join();
            }
        }
    }

    /// Returns `true` while the background sweeper thread is running.
    pub fn is_running(&self) -> bool {
        self.worker.lock().map(|s| s.is_some()).unwrap_or(false)
    }
}

impl Drop for WindowsSingletonEventSweeper {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_sweep_loop(
    engine: Arc<Win32MultiInstanceEngine>,
    cancel: CancellationToken,
    wake: Arc<(Mutex<bool>, Condvar)>,
) {
    let mut tracked: HashMap<u32, PidSweepRecord> = HashMap::new();

    while !cancel.is_cancelled() {
        if let Ok(pids) = Win32ProcessInspector::list_roblox_pids() {
            sweep_tick(&engine, &pids, Instant::now(), &mut tracked);
        }

        let Ok(guard) = wake.0.lock() else {
            break;
        };
        if *guard || cancel.is_cancelled() {
            break;
        }
        let _ = wake.1.wait_timeout(guard, SWEEP_POLL_INTERVAL);
    }
}

fn sweep_tick(
    engine: &Win32MultiInstanceEngine,
    current_pids: &[u32],
    now: Instant,
    tracked: &mut HashMap<u32, PidSweepRecord>,
) {
    let live_set: HashSet<u32> = current_pids.iter().copied().collect();
    tracked.retain(|pid, _| live_set.contains(pid));

    for &pid in current_pids {
        let entry = tracked.entry(pid).or_insert(PidSweepRecord {
            first_seen: now,
            attempts: 0,
            done: false,
        });
        if entry.done {
            continue;
        }
        if now.duration_since(entry.first_seen) < NEW_PID_GRACE_WINDOW {
            continue;
        }

        entry.attempts = entry.attempts.saturating_add(1);
        let closed = engine
            .release_singleton_event_handles_in_processes(&[pid])
            .unwrap_or(0);
        if closed > 0 || entry.attempts >= MAX_SWEEP_ATTEMPTS_PER_PID {
            entry.done = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_and_stops_cleanly_via_cancellation_token() {
        let engine = Arc::new(Win32MultiInstanceEngine::default());
        let sweeper = WindowsSingletonEventSweeper::new();
        assert!(!sweeper.is_running());

        sweeper.start(Arc::clone(&engine));
        assert!(sweeper.is_running());

        sweeper.stop();
        assert!(!sweeper.is_running());
    }
}
