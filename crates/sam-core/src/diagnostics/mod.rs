//! Diagnostics and structured audit logging module exports.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export AuditLevel, AuditLogEntry, and StructuredAuditLogger.

mod audit_logger;

pub use audit_logger::{AuditLevel, AuditLogEntry, StructuredAuditLogger};
