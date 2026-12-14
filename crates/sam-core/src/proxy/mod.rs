//! Proxy engine module exports: enums, models, parser, health prober, pool router, and loopback relay.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Wire split enums, router_contract, and upstream_handshake submodules.
//! - 1.0.0 (2026-12-13): Re-export proxy engine models, parser, prober, selector, router, transport factory, and loopback relay.

mod assignment_resolver;
mod collision_verifier;
mod enums;
mod health_prober;
mod loopback_bridge;
mod models;
mod parser;
mod pool_selector;
mod rotation_tracker;
mod router_contract;
mod transport_factory;
mod upstream_handshake;

pub use assignment_resolver::ProxyAssignmentResolver;
pub use collision_verifier::{DedicatedCollision, DedicatedCollisionVerifier};
pub use enums::{
    PoolSelectionAlgorithm, ProxyAssignmentMode, ProxyAuthConfig, ProxyHealthState,
    ProxyRotationPolicy, ProxyScheme,
};
pub use health_prober::{ProxyHealthProber, ProxyHealthReport};
pub use loopback_bridge::{LocalAuthRelayHandle, LocalLoopbackProxyBridge};
pub use models::{ProxyAssignment, ProxyDedupKey, ProxyPoolConfig, ProxyProfile};
pub use parser::{ParsedProxyBatch, ProxyListParser, RejectedProxyLine};
pub use pool_selector::ProxyPoolSelector;
pub use rotation_tracker::ProxyRotationTracker;
pub use router_contract::{ProxyRouter, ProxyRoutingPolicy, ResolvedTransport};
pub use transport_factory::ReqwestTransportFactory;
