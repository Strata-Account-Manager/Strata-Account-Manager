//! Error handling module exports for `sam-core`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export ErrorCode, SamError, SamResult, and SerializableError.

mod error_code;
mod sam_error;

pub use error_code::ErrorCode;
pub use sam_error::{SamError, SamResult, SerializableError};
