//! Safe macOS POSIX named semaphore unlinker for `/RobloxPlayerUniq`.
//!
//! Roblox on macOS creates a POSIX named semaphore (`/RobloxPlayerUniq`) to enforce
//! single-instance startup. Unlinking that semaphore immediately prior to launching a
//! sibling instance allows concurrent macOS clients without modifying Roblox binaries.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial MacOsSemaphoreGuard using direct libSystem `sem_unlink` FFI with zero external crate dependencies.

use core::ffi::CStr;
use sam_core::error::SamResult;

/// POSIX named semaphore created by Roblox Player on macOS.
pub const ROBLOX_MACOS_SEMAPHORE: &CStr = c"/RobloxPlayerUniq";

/// Unlinks Roblox's macOS singleton semaphore (`/RobloxPlayerUniq`).
///
/// Returns `Ok(true)` if the semaphore existed and was unlinked, or `Ok(false)` if it was
/// already absent (`ENOENT`) or when running on a non-macOS host.
pub fn unlink_roblox_singleton_semaphore() -> SamResult<bool> {
    unlink_named_semaphore(ROBLOX_MACOS_SEMAPHORE)
}

/// Unlinks an arbitrary POSIX named semaphore on macOS, treating `ENOENT` as a clean no-op.
pub fn unlink_named_semaphore(name: &CStr) -> SamResult<bool> {
    #[cfg(target_os = "macos")]
    {
        macos_sem::unlink_cstr(name)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        Ok(false)
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos_sem {
    use core::ffi::{CStr, c_char, c_int};
    use sam_core::error::{SamError, SamResult};
    use std::io::ErrorKind;

    unsafe extern "C" {
        fn sem_unlink(name: *const c_char) -> c_int;
    }

    pub fn unlink_cstr(name: &CStr) -> SamResult<bool> {
        // SAFETY: `name` is a valid NUL-terminated `CStr` guaranteed to outlive the `sem_unlink` call.
        let ret = unsafe { sem_unlink(name.as_ptr()) };
        if ret == 0 {
            return Ok(true);
        }
        let err = std::io::Error::last_os_error();
        if err.kind() == ErrorKind::NotFound {
            return Ok(false);
        }
        Err(SamError::process_launch(format!(
            "Failed unlinking macOS semaphore '{}': {err}",
            name.to_string_lossy()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlinking_nonexistent_semaphore_is_clean_noop() -> Result<(), Box<dyn std::error::Error>> {
        let removed = unlink_named_semaphore(c"/sam_nonexistent_sem_998877")?;
        assert!(!removed);
        Ok(())
    }
}
