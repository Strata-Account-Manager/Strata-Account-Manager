//! Geo-IP probing and Vietnam region login guard exports.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Register geo_ip_consensus and network_fingerprint submodules and export system-proxy fingerprinting helpers.
//! - 1.0.1 (2026-12-13): Remove internal contract tag from module docs.
//! - 1.0.0 (2026-12-13): Re-export GeoIpCache, GeoIpProber, VietnamLoginGuard, and RegionLoginGate.

mod geo_ip_cache;
mod geo_ip_consensus;
mod geo_ip_prober;
mod network_fingerprint;
mod vietnam_login_guard;

pub use geo_ip_cache::{GeoIpCache, GeoIpObservation};
pub use geo_ip_consensus::{parse_geo_ip_json, resolve_geo_consensus};
pub use geo_ip_prober::{GeoIpProber, ProbeTransport};
pub use network_fingerprint::{
    SystemProxySnapshot, current_network_fingerprint, detect_system_proxy, parse_os_proxy_server,
};
pub use vietnam_login_guard::{
    ContinueAnywayOnceToken, LoginTouchpoint, RegionLoginGate, RegionVerdict,
    VIETNAM_WARNING_BODY, VIETNAM_WARNING_TITLE, VietnamLoginAdvisory, VietnamLoginGuard,
};
