//! Account lifecycle enums, cookie aging stages, and saved window geometry.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Add EmailOneTimeCode and Passkey variants plus canonical display/slug helpers to AccountLoginSource.
//! - 1.0.1 (2026-12-13): Remove internal task and external project references from doc comments.
//! - 1.0.0 (2026-12-13): Initial AccountLoginSource, AccountHealthStatus, CookieAgingStage, and SavedWindowRect.

use serde::{Deserialize, Serialize};

/// Authentication origin used to add or sign into an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountLoginSource {
    /// Imported or signed in via `username:password`, `email:password`, or `phone:password` (optional TOTP).
    #[default]
    UserPass,
    /// Authenticated via Roblox Email One-Time Code flow (passwordless).
    EmailOneTimeCode,
    /// Authenticated via WebAuthn / FIDO2 Passkey flow (passwordless).
    Passkey,
    /// Imported via raw `.ROBLOSECURITY` security token.
    Cookie,
    /// Authenticated via two-way Quick Login code/QR flow.
    QuickLogin,
    /// Authenticated interactively inside an isolated WebView or external browser.
    BrowserInteractive,
}

impl AccountLoginSource {
    /// Returns the canonical `snake_case` serialization identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserPass => "user_pass",
            Self::EmailOneTimeCode => "email_one_time_code",
            Self::Passkey => "passkey",
            Self::Cookie => "cookie",
            Self::QuickLogin => "quick_login",
            Self::BrowserInteractive => "browser_interactive",
        }
    }

    /// Returns a concise English label describing the authentication method.
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::UserPass => "Password",
            Self::EmailOneTimeCode => "Email OTP",
            Self::Passkey => "Passkey",
            Self::Cookie => "Cookie",
            Self::QuickLogin => "Quick Login",
            Self::BrowserInteractive => "Browser",
        }
    }

    /// Parses a serialized or legacy string representation into an [`AccountLoginSource`].
    pub fn parse_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "user_pass" | "password" | "userpass" => Some(Self::UserPass),
            "email_one_time_code" | "email_otp" | "otp" => Some(Self::EmailOneTimeCode),
            "passkey" | "webauthn" => Some(Self::Passkey),
            "quick_login" | "quicklogin" => Some(Self::QuickLogin),
            "browser_interactive" | "browser" => Some(Self::BrowserInteractive),
            "cookie" | "raw_cookie" => Some(Self::Cookie),
            _ => None,
        }
    }
}

/// Account verification, suspension, and challenge lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountHealthStatus {
    /// Added to vault but not yet verified against Roblox.
    #[default]
    Pending,
    /// Active verification or cookie refresh is currently in flight.
    Checking,
    /// Authenticated session is healthy and not banned.
    Valid,
    /// Stored credentials or cookie were rejected as invalid/expired.
    InvalidCredentials,
    /// Interactive FunCaptcha/Arkose challenge required by user.
    CaptchaRequired,
    /// Additional 2FA, email verification, or security checkpoint required.
    SecurityCheck,
    /// Account is temporarily suspended / warned.
    BannedTemporary,
    /// Account is permanently terminated.
    BannedPermanent,
    /// Roblox returned HTTP 429 rate limiting.
    RateLimited,
    /// Network or unexpected upstream diagnostic error.
    Error,
}

impl AccountHealthStatus {
    /// Returns true if the account is considered live/usable (`Valid`, `Pending`, or `Checking`).
    pub const fn is_live(self) -> bool {
        matches!(self, Self::Valid | Self::Pending | Self::Checking)
    }

    /// Returns true if the account requires manual browser interaction to proceed.
    pub const fn requires_interaction(self) -> bool {
        matches!(
            self,
            Self::CaptchaRequired | Self::SecurityCheck | Self::InvalidCredentials
        )
    }
}

/// Visual aging stage for cookie inactivity (`> 20` days yellow -> `>= 60` days red).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum CookieAgingStage {
    /// Recently used within the safe freshness window.
    Fresh {
        /// Whole days elapsed since `last_used_utc`.
        days: u64,
    },
    /// Exceeded warning threshold; smoothly interpolates yellow -> red (`0.0..=1.0`).
    Warning {
        /// Whole days elapsed since `last_used_utc`.
        days: u64,
        /// Normalized severity ratio from `0.0` (at warning threshold) to `1.0` (at critical).
        severity_ratio: f32,
    },
    /// Reached or exceeded the critical aging threshold (red alert).
    Critical {
        /// Whole days elapsed since `last_used_utc`.
        days: u64,
    },
}

/// Persisted desktop window rectangle for multi-instance layout restoration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWindowRect {
    /// Left screen coordinate in physical pixels.
    pub x: i32,
    /// Top screen coordinate in physical pixels.
    pub y: i32,
    /// Window width in physical pixels.
    pub width: u32,
    /// Window height in physical pixels.
    pub height: u32,
}
