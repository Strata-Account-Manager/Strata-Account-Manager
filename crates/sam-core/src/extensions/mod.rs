//! Platform-agnostic Chromium browser extension management, CRX/ZIP unpacking, and two-way storage sync.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-16): Export icon_extractor, import_validator, and extension_mutator modules and structured error/import types.
//! - 1.0.2 (2026-12-16): Export loopback CDP Extensions.loadUnpacked loader (cdp_loader) for Chrome 137+ fallback verification.
//! - 1.0.1 (2026-12-16): Export source_processor module alongside sync_coordinator.
//! - 1.0.0 (2026-12-16): Initial platform-agnostic extensions module exports.

/// Loopback Chrome DevTools Protocol `Extensions.loadUnpacked` loader for Chrome 137+.
pub mod cdp_loader;
/// Magic-byte CRX2/CRX3/ZIP unpacker with Zip Slip defense, auto-flattening, and manifest validation.
pub mod crx_unpacker;
/// BLAKE3 content deduplication, write-after-validate registry, and 1-to-1 stale directory pruning.
pub mod dedup_registry;
/// Async `.crx` downloader for Chrome Web Store IDs and direct URLs.
pub mod downloader;
/// Enable/Disable toggle, 1-to-1 removal, and store-first profile extension promotion.
pub mod extension_mutator;
/// Safe manifest icon `data:` URI extractor and public-key extension ID derivation.
pub mod icon_extractor;
/// Strict validate-before-accept importer for user-selected extension files, folders, and link lists.
pub mod import_validator;
/// Multi-format link extractor for `.txt`, `.log`, `.md`, `.docx`, and `.xlsx`/`.xlsm`.
pub mod link_reader;
/// Domain models and structured reports for extension synchronization and profile import.
pub mod models;
/// Isolated Chromium profile scanner and promoter (`Import Installed From Profile`).
pub mod profile_importer;
/// `SAMData/Extensions/README.txt` bootstrapper and `extension_links.txt` writer.
pub mod readme_bootstrap;
/// Local archive and unpacked folder validation processor and launch-path normalizer.
pub mod source_processor;
/// Stale-lock-protected two-way storage sync for Local, Sync, and IndexedDB extension data.
pub mod storage_sync;
/// Top-level extension sync orchestrator and canonical launch-path normalizer.
pub mod sync_coordinator;

pub use cdp_loader::{CdpExtensionLoader, CdpLoadReport, CdpLoadedExtension, CdpRejectedExtension};
pub use crx_unpacker::ExtensionPackageUnpacker;
pub use dedup_registry::{ExtensionDedupRegistry, TrackedUnpackedExtension};
pub use downloader::ExtensionCrxDownloader;
pub use extension_mutator::{ExtensionMutator, ProfilePromoteReport};
pub use icon_extractor::ExtensionIconExtractor;
pub use import_validator::{ExtensionImportValidator, ImportValidationBatch};
pub use link_reader::ExtensionLinkReader;
pub use models::{
    ExtensionErrorCategory, ExtensionFailureDetail, ExtensionImportOutcome, ExtensionItemStatus,
    ExtensionLinkEntry, ExtensionLinkKind, ExtensionLogEntry, ExtensionManifestMeta,
    ExtensionSourceKind, ExtensionSyncSummary, InstalledExtensionRecord, ProfileExtensionCandidate,
    StorageSyncReport,
};
pub use profile_importer::{ProfileExtensionImporter, PromoteExtensionResult};
pub use readme_bootstrap::{ExtensionReadmeBootstrap, UI_LINKS_FILENAME};
pub use source_processor::{ArchiveSourceDescriptor, normalize_launch_path};
pub use storage_sync::{EXTENSION_STORAGE_SUBDIRS, ExtensionStorageSync};
pub use sync_coordinator::ExtensionSyncCoordinator;
