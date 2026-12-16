//! Pure-Rust Windows multi-instance engine holding `ROBLOX_singletonMutex` and remotely
//! closing `ROBLOX_singletonEvent` handles inside `RobloxPlayerBeta.exe` processes.
//!
//! Important Windows invariant: `SAM` deliberately holds **only** `ROBLOX_singletonMutex` and
//! NEVER pre-creates `ROBLOX_singletonEvent`, because newer Roblox clients call `CreateEventW`
//! and exit if `ROBLOX_singletonEvent` already exists.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Remove `CreateEventW("ROBLOX_singletonEvent")` hold; hold only `ROBLOX_singletonMutex` and add targeted `release_singleton_event_handles_in_processes`.
//! - 1.0.1 (2026-12-13): Scope unsafe_code lint strictly to isolated Win32 mutex/event FFI helpers.
//! - 1.0.0 (2026-12-13): Initial Win32MultiInstanceEngine with RAII mutex guard and NT singleton event cleanup.

use crate::nt_handle_closer;
#[cfg(windows)]
use crate::nt_handle_closer::SafeWinHandle;
use sam_core::error::{SamError, SamResult};
use sam_core::launcher::MultiInstanceStatus;
use std::sync::Mutex;

/// Standard Roblox Windows singleton mutex name.
pub const ROBLOX_SINGLETON_MUTEX: &str = "ROBLOX_singletonMutex";
/// Standard Roblox Windows singleton event name used by newer client builds.
pub const ROBLOX_SINGLETON_EVENT: &str = "ROBLOX_singletonEvent";

#[derive(Default)]
struct EngineState {
    enabled: bool,
    #[cfg(windows)]
    mutex_handle: Option<SafeWinHandle>,
    closed_remote_handles: usize,
}

/// Manages Windows multi-instance singleton objects cleanly via RAII `Drop`.
pub struct Win32MultiInstanceEngine {
    mutex_name: String,
    event_name: String,
    state: Mutex<EngineState>,
}

impl Default for Win32MultiInstanceEngine {
    fn default() -> Self {
        Self::new(ROBLOX_SINGLETON_MUTEX, ROBLOX_SINGLETON_EVENT)
    }
}

impl Win32MultiInstanceEngine {
    /// Creates a new engine targeting custom or default Roblox singleton names.
    pub fn new(mutex_name: impl Into<String>, event_name: impl Into<String>) -> Self {
        Self {
            mutex_name: mutex_name.into(),
            event_name: event_name.into(),
            state: Mutex::new(EngineState::default()),
        }
    }

    /// Enables or disables multi-instance mode. Disabled by default until opted in.
    pub fn set_enabled(&self, enabled: bool) -> SamResult<MultiInstanceStatus> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| SamError::internal("Multi-instance state mutex poisoned"))?;

        if !enabled {
            guard.enabled = false;
            #[cfg(windows)]
            {
                guard.mutex_handle = None;
            }
            return Ok(MultiInstanceStatus {
                supported: cfg!(windows),
                enabled: false,
                singleton_guard_active: false,
                closed_remote_handles: guard.closed_remote_handles,
                ..Default::default()
            });
        }

        #[cfg(windows)]
        {
            if guard.mutex_handle.is_none() {
                guard.mutex_handle = Some(create_named_mutex(&self.mutex_name)?);
            }
            guard.enabled = true;
            Ok(MultiInstanceStatus {
                supported: true,
                enabled: true,
                singleton_guard_active: guard.mutex_handle.is_some(),
                closed_remote_handles: guard.closed_remote_handles,
                ..Default::default()
            })
        }

        #[cfg(not(windows))]
        {
            Err(SamError::platform_unsupported(
                "Win32MultiInstanceEngine requires Windows",
            ))
        }
    }

    /// Closes ONLY `ROBLOX_singletonEvent` handles inside `target_pids` (safe pre-launch & periodic sweep).
    pub fn release_singleton_event_handles_in_processes(
        &self,
        target_pids: &[u32],
    ) -> SamResult<usize> {
        let mut total_closed = 0usize;
        for &pid in target_pids {
            total_closed += nt_handle_closer::close_named_sync_handles(pid, &self.event_name)?;
        }
        if total_closed > 0 {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| SamError::internal("Multi-instance state mutex poisoned"))?;
            guard.closed_remote_handles += total_closed;
        }
        Ok(total_closed)
    }

    /// Closes both `ROBLOX_singletonEvent` and `ROBLOX_singletonMutex` handles inside `target_pids`
    /// (used once when enabling Multi-Instance while a Roblox client was already running).
    pub fn release_singleton_handles_in_processes(&self, target_pids: &[u32]) -> SamResult<usize> {
        let mut total_closed = 0usize;
        for &pid in target_pids {
            total_closed += nt_handle_closer::close_named_sync_handles(pid, &self.event_name)?;
            total_closed += nt_handle_closer::close_named_sync_handles(pid, &self.mutex_name)?;
        }
        if total_closed > 0 {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| SamError::internal("Multi-instance state mutex poisoned"))?;
            guard.closed_remote_handles += total_closed;
        }
        Ok(total_closed)
    }

    /// Returns a snapshot of the current multi-instance status.
    pub fn status(&self) -> MultiInstanceStatus {
        let Ok(guard) = self.state.lock() else {
            return MultiInstanceStatus {
                supported: cfg!(windows),
                ..Default::default()
            };
        };

        #[cfg(windows)]
        let active = guard.mutex_handle.is_some();
        #[cfg(not(windows))]
        let active = false;

        MultiInstanceStatus {
            supported: cfg!(windows),
            enabled: guard.enabled,
            singleton_guard_active: active,
            closed_remote_handles: guard.closed_remote_handles,
            ..Default::default()
        }
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn create_named_mutex(name: &str) -> SamResult<SafeWinHandle> {
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let wide = to_wide_null(name);
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 string and security attrs are NULL.
    let raw = unsafe { CreateMutexW(core::ptr::null(), 1, wide.as_ptr()) };
    SafeWinHandle::new(raw).ok_or_else(|| {
        SamError::process_launch(format!("CreateMutexW failed for singleton '{name}'"))
    })
}

#[cfg(all(test, windows))]
#[allow(unsafe_code)]
mod tests {
    use super::*;
    use uuid::Uuid;
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateEventW;

    #[test]
    fn holds_mutex_only_and_closes_external_singleton_event_cleanly()
    -> Result<(), Box<dyn std::error::Error>> {
        let suffix = Uuid::new_v4().simple().to_string();
        let mutex_name = format!("SAM_TEST_MUTEX_{suffix}");
        let event_name = format!("SAM_TEST_EVENT_{suffix}");

        let engine = Win32MultiInstanceEngine::new(mutex_name, event_name.clone());
        assert!(!engine.status().enabled);

        let enabled = engine.set_enabled(true)?;
        assert!(enabled.supported);
        assert!(enabled.enabled);
        assert!(enabled.singleton_guard_active);

        // Verify engine did NOT pre-create `event_name` (`GetLastError` must NOT be `ERROR_ALREADY_EXISTS`).
        let wide_ev = to_wide_null(&event_name);
        // SAFETY: Test creates a fresh named event to simulate a newly spawned Roblox client.
        let raw_ev = unsafe { CreateEventW(core::ptr::null(), 1, 0, wide_ev.as_ptr()) };
        let last_err = unsafe { GetLastError() };
        assert_ne!(
            last_err, ERROR_ALREADY_EXISTS,
            "Win32MultiInstanceEngine must never pre-create ROBLOX_singletonEvent"
        );
        let _simulated_roblox_event =
            SafeWinHandle::new(raw_ev).ok_or("failed creating simulated test event")?;

        // Verify NT handle closer locates and closes the simulated Roblox singleton event handle.
        let closed = engine.release_singleton_event_handles_in_processes(&[std::process::id()])?;
        assert!(closed >= 1);

        let disabled = engine.set_enabled(false)?;
        assert!(!disabled.enabled);
        assert!(!disabled.singleton_guard_active);
        Ok(())
    }
}
