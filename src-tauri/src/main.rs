//! Desktop binary entry point for Strata Account Manager (`SAM`).
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Normalize entry-point changelog wording.
//! - 1.0.0 (2026-12-13): Initial Tauri v2 entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    sam_app_lib::run();
}
