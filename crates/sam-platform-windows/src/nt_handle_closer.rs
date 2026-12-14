//! Pure-Rust Windows NT handle enumeration, named-object inspection, and safe remote handle closing.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-13): Scope unsafe_code lint strictly to SafeWinHandle RAII guard and isolated NT FFI submodule.
//! - 1.0.1 (2026-12-13): Extract open disk file scanner into nt_file_scanner and expose crate-internal handle enumeration.
//! - 1.0.0 (2026-12-13): Initial native NtQuerySystemInformation and DuplicateHandle utilities.

use sam_core::error::{SamError, SamResult};

/// RAII wrapper around a raw Win32 `HANDLE` that always closes cleanly on `Drop`.
#[cfg(windows)]
#[derive(Debug)]
pub struct SafeWinHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
#[allow(unsafe_code)]
// SAFETY: Win32 kernel handles are process-global opaque identifiers and safe to send across threads.
unsafe impl Send for SafeWinHandle {}
#[cfg(windows)]
#[allow(unsafe_code)]
// SAFETY: Shared references only read the raw handle value; closing occurs exclusively in `Drop`.
unsafe impl Sync for SafeWinHandle {}

#[cfg(windows)]
impl SafeWinHandle {
    /// Wraps a non-null, non-invalid Win32 handle.
    pub fn new(raw: windows_sys::Win32::Foundation::HANDLE) -> Option<Self> {
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(raw))
        }
    }

    /// Returns the raw underlying Win32 handle.
    pub fn as_raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
impl Drop for SafeWinHandle {
    fn drop(&mut self) {
        // SAFETY: `SafeWinHandle` owns this valid kernel handle exclusively and closes it once.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod nt_impl {
    use super::*;
    use windows_sys::Win32::Foundation::{
        DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, NTSTATUS,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE,
    };

    const SYSTEM_EXTENDED_HANDLE_INFORMATION: u32 = 64;
    const OBJECT_NAME_INFORMATION: u32 = 1;
    const OBJECT_TYPE_INFORMATION: u32 = 2;
    const STATUS_INFO_LENGTH_MISMATCH: NTSTATUS = -1073741820i32; // 0xC0000004

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SystemHandleTableEntryInfoEx {
        object: *mut core::ffi::c_void,
        unique_process_id: usize,
        handle_value: usize,
        granted_access: u32,
        creator_back_trace_index: u16,
        object_type_index: u16,
        handle_attributes: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct SystemHandleInformationExHeader {
        number_of_handles: usize,
        reserved: usize,
    }

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(
            system_information_class: u32,
            system_information: *mut core::ffi::c_void,
            system_information_length: u32,
            return_length: *mut u32,
        ) -> NTSTATUS;

        fn NtQueryObject(
            handle: HANDLE,
            object_information_class: u32,
            object_information: *mut core::ffi::c_void,
            object_information_length: u32,
            return_length: *mut u32,
        ) -> NTSTATUS;
    }

    /// Queries all kernel handles currently owned by `target_pid`.
    pub(crate) fn list_process_handle_values(target_pid: u32) -> SamResult<Vec<usize>> {
        let mut capacity: usize = 1024 * 1024;
        let mut buffer: Vec<u8> = vec![0u8; capacity];

        for _ in 0..8 {
            let mut returned: u32 = 0;
            // SAFETY: `buffer` is valid writable memory of `capacity` bytes for `NtQuerySystemInformation`.
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_EXTENDED_HANDLE_INFORMATION,
                    buffer.as_mut_ptr().cast(),
                    capacity as u32,
                    &mut returned,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                capacity = (returned as usize).max(capacity.saturating_mul(2)) + 65_536;
                buffer.resize(capacity, 0);
                continue;
            }
            if status < 0 {
                return Err(SamError::process_launch(format!(
                    "NtQuerySystemInformation failed with NTSTATUS 0x{:08X}",
                    status as u32
                )));
            }
            if buffer.len() < core::mem::size_of::<SystemHandleInformationExHeader>() {
                return Ok(Vec::new());
            }

            // SAFETY: Header is aligned and bounded by `buffer.len()`.
            let header = unsafe { &*(buffer.as_ptr().cast::<SystemHandleInformationExHeader>()) };
            let entry_size = core::mem::size_of::<SystemHandleTableEntryInfoEx>();
            let entries_offset = core::mem::size_of::<SystemHandleInformationExHeader>();
            let max_entries = (buffer.len().saturating_sub(entries_offset)) / entry_size;
            let count = header.number_of_handles.min(max_entries);

            let mut handles = Vec::new();
            let base_ptr = unsafe {
                buffer
                    .as_ptr()
                    .add(entries_offset)
                    .cast::<SystemHandleTableEntryInfoEx>()
            };
            for i in 0..count {
                // SAFETY: `i < count <= max_entries`, strictly within `buffer`.
                let entry = unsafe { core::ptr::read_unaligned(base_ptr.add(i)) };
                if entry.unique_process_id == target_pid as usize {
                    handles.push(entry.handle_value);
                }
            }
            return Ok(handles);
        }

        Err(SamError::process_launch(
            "NtQuerySystemInformation exceeded buffer growth limit",
        ))
    }

    fn query_object_unicode_string(handle: HANDLE, info_class: u32) -> Option<String> {
        let mut buf = vec![0u8; 4096];
        let mut ret_len: u32 = 0;
        // SAFETY: `buf` is valid writable memory of 4096 bytes for `NtQueryObject`.
        let status = unsafe {
            NtQueryObject(
                handle,
                info_class,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut ret_len,
            )
        };
        if status < 0 || buf.len() < core::mem::size_of::<UnicodeString>() {
            return None;
        }
        // SAFETY: `OBJECT_NAME_INFORMATION` and `OBJECT_TYPE_INFORMATION` both start with `UNICODE_STRING`.
        let ustr = unsafe { &*(buf.as_ptr().cast::<UnicodeString>()) };
        if ustr.buffer.is_null() || ustr.length == 0 {
            return None;
        }
        let u16_len = (ustr.length / 2) as usize;
        // SAFETY: `ustr.buffer` points inside `buf` for `u16_len` UTF-16 units.
        let slice = unsafe { core::slice::from_raw_parts(ustr.buffer, u16_len) };
        Some(String::from_utf16_lossy(slice))
    }

    /// Closes any `Event` or `Mutant` handle in `target_pid` whose NT object name contains `name_needle`.
    pub fn close_named_sync_handles(target_pid: u32, name_needle: &str) -> SamResult<usize> {
        let handle_values = list_process_handle_values(target_pid)?;
        if handle_values.is_empty() {
            return Ok(0);
        }

        // SAFETY: Opening target process with `PROCESS_DUP_HANDLE` is read/duplicate-scoped.
        let proc_raw = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, target_pid) };
        let Some(proc_handle) = SafeWinHandle::new(proc_raw) else {
            return Ok(0);
        };
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle that does not need closing.
        let current_proc = unsafe { GetCurrentProcess() };
        let needle_lower = name_needle.to_ascii_lowercase();
        let mut closed = 0usize;

        for raw_val in handle_values {
            let mut dup_raw: HANDLE = core::ptr::null_mut();
            // SAFETY: Duplicates handle into current process for safe inspection.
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

            // Query type first; `ObjectTypeInformation` never blocks on synchronous named pipes.
            let Some(obj_type) = query_object_unicode_string(dup_guard.as_raw(), OBJECT_TYPE_INFORMATION) else {
                continue;
            };
            if !obj_type.eq_ignore_ascii_case("Event") && !obj_type.eq_ignore_ascii_case("Mutant") {
                continue;
            }

            let Some(obj_name) = query_object_unicode_string(dup_guard.as_raw(), OBJECT_NAME_INFORMATION) else {
                continue;
            };
            if obj_name.to_ascii_lowercase().contains(&needle_lower) {
                drop(dup_guard);
                let mut sink: HANDLE = core::ptr::null_mut();
                // SAFETY: `DUPLICATE_CLOSE_SOURCE` atomically closes the handle in `target_pid`.
                let closed_ok = unsafe {
                    DuplicateHandle(
                        proc_handle.as_raw(),
                        raw_val as HANDLE,
                        current_proc,
                        &mut sink,
                        0,
                        0,
                        DUPLICATE_CLOSE_SOURCE,
                    )
                };
                if let Some(s) = SafeWinHandle::new(sink) {
                    drop(s);
                }
                if closed_ok != 0 {
                    closed += 1;
                }
            }
        }

        Ok(closed)
    }
}

/// Lists all raw kernel handle values owned by `target_pid` (Windows-only helper).
#[cfg(windows)]
pub(crate) fn list_process_handle_values(target_pid: u32) -> SamResult<Vec<usize>> {
    nt_impl::list_process_handle_values(target_pid)
}

/// Closes any `Event` or `Mutant` kernel handle in `target_pid` whose name contains `name_needle`.
pub fn close_named_sync_handles(target_pid: u32, name_needle: &str) -> SamResult<usize> {
    #[cfg(windows)]
    {
        nt_impl::close_named_sync_handles(target_pid, name_needle)
    }
    #[cfg(not(windows))]
    {
        let _ = (target_pid, name_needle);
        Err(SamError::platform_unsupported(
            "NT handle closing is only supported on Windows",
        ))
    }
}
