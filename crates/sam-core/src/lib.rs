//! Strata Account Manager (`SAM`) platform-agnostic core library.
//!
//! @version 1.0.6
//! Changelog:
//! - 1.0.6 (2026-12-16): Export platform-agnostic browser extensions management module (`extensions`).
//! - 1.0.5 (2026-12-13): Wire launcher, remote loopback/pairing API, and signed auto-updater modules.
//! - 1.0.4 (2026-12-13): Wire account tools suite, BatchToolRunner, maintenance scheduler, and ToolRegistry.
//! - 1.0.3 (2026-12-13): Wire proxy engine and unified Roblox HTTP API pipeline modules.
//! - 1.0.2 (2026-12-13): Remove internal specification and rule identifiers from public module docs.
//! - 1.0.1 (2026-12-13): Wire core modules (error, security, diagnostics, config, account, totp, storage, importers, region).
//! - 1.0.0 (2026-12-13): Initial core crate bootstrap.

#![forbid(unsafe_code)]

/// Account domain models, numeric prefix group sorting, and multi-format input parser.
pub mod account;
/// Centralized schema-validated configuration registry.
pub mod config;
/// Rotating redaction-enforced audit logger and live console broadcast stream.
pub mod diagnostics;
/// Structured typed error catalog and redaction-safe UI error payloads.
pub mod error;
/// Platform-agnostic Chromium browser extension manager, CRX/ZIP unpacker, and two-way storage sync.
pub mod extensions;
/// Legacy migration importers for external account and proxy formats.
pub mod importers;
/// Cross-platform client launcher contracts, URI builder, and batch coordinator.
pub mod launcher;
/// Per-account proxy pool, rotation, collision verifier, transport factory, and loopback auth relay.
pub mod proxy;
/// Cookie-free Geo-IP probing and Vietnam region login guard.
pub mod region;
/// Hardened loopback HTTP API and end-to-end encrypted Mobile Companion pairing server.
pub mod remote;
/// Unified Roblox HTTP pipeline, authentication, Quick Login, presence, and server exploration APIs.
pub mod roblox_api;
/// Zeroizing secrets, log redaction, and `vault.samv` Argon2id + AES-256-GCM cryptography.
pub mod security;
/// Thread-safe crash-resilient atomic vault store and repository trait.
pub mod storage;
/// Account automation tools, batch execution engine, maintenance scheduler, and tool registry.
pub mod tools;
/// RFC 6238 TOTP and static 6-digit backup code resolver.
pub mod totp;
/// Signed staged auto-updater with SHA-256, Ed25519, and rollback protection.
pub mod updates;

/// Official product display name (immutable brand constant).
pub const APP_NAME: &str = "Strata Account Manager";

/// Official product abbreviation (immutable brand constant).
pub const APP_ABBREVIATION: &str = "SAM";

/// Current crate semantic version string.
pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Returns a concise, secret-free runtime identity banner.
pub fn runtime_identity() -> String {
    format!("{APP_NAME} ({APP_ABBREVIATION}) v{CORE_VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_identity_contains_official_brand_and_version() {
        let banner = runtime_identity();
        assert!(banner.contains("Strata Account Manager"));
        assert!(banner.contains("(SAM)"));
        assert!(banner.contains(CORE_VERSION));
    }
}
