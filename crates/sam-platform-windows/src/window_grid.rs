//! Multi-monitor Windows client grid layout calculator, window titler, and rect store.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Scope unsafe_code lint strictly to isolated Win32 window FFI submodule.
//! - 1.0.0 (2026-12-13): Initial WindowsWindowGridManager supporting non-overlapping multi-monitor grids and tracker-ID persistence.

use sam_core::error::{SamError, SamResult};
use sam_core::launcher::WindowRect;
use std::collections::HashMap;
use std::sync::Mutex;

/// Arranges multiple Roblox client windows cleanly across one or more monitors.
#[derive(Default)]
pub struct WindowsWindowGridManager {
    saved_rects: Mutex<HashMap<String, WindowRect>>,
}

impl WindowsWindowGridManager {
    /// Creates an empty window grid manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Formats the standard `SAM` window title for an account session.
    pub fn format_window_title(username: &str, alias: Option<&str>) -> String {
        match alias.map(str::trim).filter(|a| !a.is_empty()) {
            Some(a) => format!("[SAM] @{username} ({a})"),
            None => format!("[SAM] @{username}"),
        }
    }

    /// Computes non-overlapping screen rectangles for `window_count` windows distributed across `monitors`.
    pub fn compute_window_grid(window_count: usize, monitors: &[WindowRect]) -> Vec<WindowRect> {
        if window_count == 0 || monitors.is_empty() {
            return Vec::new();
        }

        let mon_count = monitors.len();
        let base_per_mon = window_count / mon_count;
        let remainder = window_count % mon_count;
        let mut results = Vec::with_capacity(window_count);

        for (mon_idx, monitor) in monitors.iter().enumerate() {
            let count_here = base_per_mon + usize::from(mon_idx < remainder);
            if count_here == 0 || monitor.width <= 0 || monitor.height <= 0 {
                continue;
            }

            let cols = (count_here as f64).sqrt().ceil() as i32;
            let rows = ((count_here as f64) / (cols as f64)).ceil() as i32;
            let cell_w = monitor.width / cols.max(1);
            let cell_h = monitor.height / rows.max(1);

            for slot in 0..count_here {
                let col = (slot as i32) % cols;
                let row = (slot as i32) / cols;
                results.push(WindowRect {
                    x: monitor.x + col * cell_w,
                    y: monitor.y + row * cell_h,
                    width: cell_w,
                    height: cell_h,
                });
            }
        }

        results
    }

    /// Saves a preferred window rectangle keyed by `browser_tracker_id`.
    pub fn save_rect(&self, browser_tracker_id: impl Into<String>, rect: WindowRect) -> SamResult<()> {
        let mut map = self
            .saved_rects
            .lock()
            .map_err(|_| SamError::internal("Window rect store poisoned"))?;
        map.insert(browser_tracker_id.into(), rect);
        Ok(())
    }

    /// Retrieves a previously saved rectangle for `browser_tracker_id`.
    pub fn saved_rect(&self, browser_tracker_id: &str) -> Option<WindowRect> {
        self.saved_rects
            .lock()
            .ok()
            .and_then(|map| map.get(browser_tracker_id).copied())
    }

    /// Applies `rect` and optional `title` to the main top-level window of `pid` on Windows.
    pub fn apply_to_process_window(
        &self,
        pid: u32,
        rect: WindowRect,
        title: Option<&str>,
    ) -> SamResult<bool> {
        #[cfg(windows)]
        {
            Ok(win_grid::move_and_title_process_window(pid, rect, title))
        }
        #[cfg(not(windows))]
        {
            let _ = (pid, rect, title);
            Err(SamError::platform_unsupported(
                "Window arrangement requires Windows",
            ))
        }
    }

    /// Enumerates visible top-level windows for `pids` and tiles them across `monitors`.
    pub fn arrange_pids_on_monitors(&self, pids: &[u32], monitors: &[WindowRect]) -> SamResult<usize> {
        let rects = Self::compute_window_grid(pids.len(), monitors);
        let mut arranged = 0usize;
        for (&pid, &rect) in pids.iter().zip(rects.iter()) {
            if self.apply_to_process_window(pid, rect, None)? {
                arranged += 1;
            }
        }
        Ok(arranged)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win_grid {
    use super::*;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SWP_NOACTIVATE, SWP_NOZORDER,
        SetWindowPos, SetWindowTextW,
    };

    struct FindWindowCtx {
        target_pid: u32,
        found: Option<HWND>,
    }

    unsafe extern "system" fn find_main_window_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points to stack-allocated `FindWindowCtx`.
        let ctx = unsafe { &mut *(lparam as *mut FindWindowCtx) };
        let mut pid: u32 = 0;
        // SAFETY: `GetWindowThreadProcessId` writes into valid stack `pid`.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        // SAFETY: `IsWindowVisible` only queries window visibility style.
        if pid == ctx.target_pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            ctx.found = Some(hwnd);
            return 0;
        }
        1
    }

    pub fn move_and_title_process_window(
        pid: u32,
        rect: WindowRect,
        title: Option<&str>,
    ) -> bool {
        let mut ctx = FindWindowCtx {
            target_pid: pid,
            found: None,
        };
        // SAFETY: `ctx` remains valid on stack during synchronous `EnumWindows`.
        unsafe {
            EnumWindows(
                Some(find_main_window_cb),
                core::ptr::from_mut(&mut ctx) as LPARAM,
            );
        }
        let Some(hwnd) = ctx.found else {
            return false;
        };

        // SAFETY: `hwnd` is a valid top-level window handle belonging to `pid`.
        let moved = unsafe {
            SetWindowPos(
                hwnd,
                core::ptr::null_mut(),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) != 0
        };

        if let Some(new_title) = title {
            let wide: Vec<u16> = new_title.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: `wide` is a NUL-terminated UTF-16 string.
            unsafe {
                SetWindowTextW(hwnd, wide.as_ptr());
            }
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects_overlap(a: WindowRect, b: WindowRect) -> bool {
        a.x < b.x + b.width
            && a.x + a.width > b.x
            && a.y < b.y + b.height
            && a.y + a.height > b.y
    }

    #[test]
    fn computes_non_overlapping_grids_for_2_4_6_9_12_windows_across_monitors() {
        let monitors = [
            WindowRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            WindowRect {
                x: 1920,
                y: 0,
                width: 2560,
                height: 1400,
            },
        ];

        for count in [2usize, 4, 6, 9, 12] {
            let single = WindowsWindowGridManager::compute_window_grid(count, &monitors[..1]);
            assert_eq!(single.len(), count);
            for i in 0..single.len() {
                assert!(single[i].width > 0 && single[i].height > 0);
                for j in (i + 1)..single.len() {
                    assert!(!rects_overlap(single[i], single[j]));
                }
            }

            let multi = WindowsWindowGridManager::compute_window_grid(count, &monitors);
            assert_eq!(multi.len(), count);
            for i in 0..multi.len() {
                for j in (i + 1)..multi.len() {
                    assert!(!rects_overlap(multi[i], multi[j]));
                }
            }
        }

        assert_eq!(
            WindowsWindowGridManager::format_window_title("alice", Some("Main")),
            "[SAM] @alice (Main)"
        );
    }
}
