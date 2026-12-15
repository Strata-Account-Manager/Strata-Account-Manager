//! Compatibility re-exports bridging `sam_core::extensions` inside `src-tauri::browser`.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Delegate CRX2/CRX3/ZIP unpacking and synchronization to platform-agnostic sam_core::extensions.
//! - 1.0.0 (2026-12-13): Initial CrxExtensionUnpacker supporting Cr24 v2/v3 headers, Zip Slip defense, and deleted-source cleanup.

pub use sam_core::extensions::{
    ExtensionPackageUnpacker as CrxExtensionUnpacker,
    ExtensionSyncSummary as ExtensionSyncReport,
    TrackedUnpackedExtension as SyncedExtensionEntry,
};
