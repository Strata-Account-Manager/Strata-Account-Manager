//! Roblox authentication, session health, launch ticket, and two-way Quick Login exports.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Export EmailOtpChallenge, EmailOtpLoginService, and detect_credential_ctype.
//! - 1.0.3 (2026-12-15): Re-export RedeemedQuickLogin from quick_login_models.
//! - 1.0.2 (2026-12-14): Wire username_resolver submodule and export UsernameResolver & ResolvedRobloxUser.
//! - 1.0.1 (2026-12-14): Wire quick_login_models submodule.
//! - 1.0.0 (2026-12-13): Re-export SessionAuthenticator, AccountHealthEvaluator, AuthTicketClient, and QuickLoginService.

mod auth_ticket;
mod authenticator;
mod email_otp_login;
mod health_evaluator;
mod quick_login;
mod quick_login_models;
mod username_resolver;

pub use auth_ticket::AuthTicketClient;
pub use authenticator::{SessionAuthenticator, detect_credential_ctype};
pub use email_otp_login::{EmailOtpChallenge, EmailOtpLoginService};
pub use health_evaluator::{AccountHealthEvaluator, AccountHealthReport, AuthenticatedUserProfile};
pub use quick_login::{
    InboundQuickLoginSession, InboundQuickLoginStatus, OutboundDevicePrompt, QuickLoginService,
    RedeemedQuickLogin,
};
pub use username_resolver::{ResolvedRobloxUser, UsernameResolver};
