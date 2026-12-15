//! Unified Roblox HTTP pipeline module exports (CSRF, rate limit, challenge solver, pipeline).
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Register pipeline_dispatch internal helper module.
//! - 1.0.3 (2026-12-15): Export LiveChallengeSession, SessionCookieJar, and extract_roblox_error_detail from challenge_session.rs.
//! - 1.0.2 (2026-12-14): Wire interactive_challenge module and re-export InteractiveChallengeService & ChallengeMethodOption.
//! - 1.0.1 (2026-12-13): Wire split pipeline/types.rs submodule.
//! - 1.0.0 (2026-12-13): Re-export RobloxHttpPipeline, CsrfTokenCache, RateLimitBackoffPolicy, and challenge solvers.

mod challenge_parser;
mod challenge_session;
mod csrf_cache;
mod http_pipeline;
mod interactive_challenge;
mod interactive_challenge_models;
mod pipeline_dispatch;
mod rate_limit;
mod two_step_solver;
mod types;

pub use challenge_parser::{
    ChallengeEnvelopeParser, ChallengeKind, ParsedChallengeEnvelope, TwoStepMediaType,
};
pub use challenge_session::{
    LiveChallengeSession, SessionCookieJar, extract_roblox_error_detail,
};
pub use csrf_cache::CsrfTokenCache;
pub use http_pipeline::RobloxHttpPipeline;
pub use interactive_challenge::{ChallengeMethodOption, InteractiveChallengeService};
pub use rate_limit::RateLimitBackoffPolicy;
pub use two_step_solver::{
    ChallengeReplayHeaders, ChallengeResolution, InteractiveChallengeSignal,
    MAX_CHALLENGE_ATTEMPTS, TwoStepAutoSolver,
};
pub use types::{PipelineRequest, PipelineResponse};
