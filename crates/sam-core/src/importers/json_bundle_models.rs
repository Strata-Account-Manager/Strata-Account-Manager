//! External JSON account and proxy bundle import models.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial structured models for imported external JSON account/proxy bundles.

use crate::account::AccountRecord;
use crate::security::SecretString;

/// Imported external proxy profile entry ready for conversion into runtime proxy profiles.
#[derive(Debug, Clone)]
pub struct ImportedProxyEntry {
    /// Original proxy identifier string.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Scheme (`http`, `https`, `socks4`, `socks5`).
    pub proxy_type: String,
    /// Proxy hostname or IP literal.
    pub host: String,
    /// Proxy port (`1..=65535`).
    pub port: u16,
    /// Auth mode (`none`, `user_pass`, `token`, `ip_whitelist`).
    pub auth_type: String,
    /// Optional proxy username.
    pub username: Option<String>,
    /// Optional zeroized proxy password.
    pub password: Option<SecretString>,
    /// Optional zeroized proxy API/bearer token.
    pub token: Option<SecretString>,
    /// Rotation mode string.
    pub rotation_mode: String,
    /// Optional sticky session identifier.
    pub session_id: Option<String>,
    /// Free-form notes.
    pub notes: String,
    /// Whether TLS certificate verification was enabled.
    pub verify_ssl: bool,
    /// Connection timeout in milliseconds.
    pub timeout_conn_ms: u64,
    /// Read timeout in milliseconds.
    pub timeout_read_ms: u64,
}

/// Imported external proxy pool definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedProxyPool {
    /// Pool identifier.
    pub id: String,
    /// Pool display name.
    pub name: String,
    /// Selection algorithm label (`round_robin`, `lowest_latency`, etc.).
    pub algorithm: String,
    /// Member proxy IDs.
    pub proxy_ids: Vec<String>,
}

/// Imported per-account proxy assignment from a legacy JSON proxy store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedProxyAssignment {
    /// Target account UUID string.
    pub account_id: String,
    /// Assignment mode (`none`, `dedicated`, `shared`, `pool`).
    pub mode: String,
    /// Assigned proxy ID (if dedicated/shared).
    pub proxy_id: Option<String>,
    /// Assigned pool ID (if pool mode).
    pub pool_id: Option<String>,
}

/// Unified import bundle returned by [`crate::importers::ExternalJsonBundleImporter`].
#[derive(Debug, Clone)]
pub struct ExternalJsonImportBundle {
    /// Imported account records.
    pub accounts: Vec<AccountRecord>,
    /// Imported proxy profiles.
    pub proxies: Vec<ImportedProxyEntry>,
    /// Imported proxy pools.
    pub pools: Vec<ImportedProxyPool>,
    /// Imported per-account proxy assignments.
    pub assignments: Vec<ImportedProxyAssignment>,
    /// Optional global default proxy ID from `proxies.json`.
    pub default_proxy_id: Option<String>,
    /// Non-fatal import diagnostics.
    pub warnings: Vec<String>,
}
