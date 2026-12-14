//! Two-factor TOTP and static backup code module exports.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export TotpOrBackupResolver and ResolvedTwoFactorCode.

mod resolver;

pub use resolver::{
    ResolvedTwoFactorCode, TOTP_DIGITS, TOTP_PERIOD_SECONDS, TotpOrBackupResolver,
    TwoFactorCodeSource,
};
