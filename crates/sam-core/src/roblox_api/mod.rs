//! Roblox API subsystem exports: HTTP pipeline, authentication, and games/server exploration.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export auth, games, and pipeline submodules.

/// Authentication, session health evaluation, launch tickets, and two-way Quick Login.
pub mod auth;
/// Presence batching, thumbnail coalescing, server lists, VIP links, region ping, and player finder.
pub mod games;
/// Unified single choke-point HTTP pipeline with CSRF rotation, rate limiting, and 2FA challenge replay.
pub mod pipeline;
