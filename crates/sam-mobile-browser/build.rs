//! Build script linking native Android Kotlin and iOS Swift mobile browser bridges.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial tauri-plugin build script registering android/ and ios/ native paths.

const COMMANDS: &[&str] = &["open_browser"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS)
        .android_path("android")
        .ios_path("ios")
        .build();
}
