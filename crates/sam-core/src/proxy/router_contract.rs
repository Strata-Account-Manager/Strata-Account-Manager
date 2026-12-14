//! Proxy routing contract (`ProxyRouter`), resolved transport, and fallback policy types.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Extract ProxyRouter trait and transport types from assignment_resolver.rs.

use crate::error::SamResult;
use crate::proxy::ProxyProfile;
use crate::region::ProbeTransport;
use uuid::Uuid;

/// Concrete transport chosen for an outbound Roblox or Geo-IP request.
#[derive(Debug, Clone)]
pub enum ResolvedTransport {
    /// Direct host network connection.
    Direct,
    /// Isolated upstream proxy profile.
    Proxy(ProxyProfile),
}

impl ResolvedTransport {
    /// Converts this routing decision into a [`ProbeTransport`] for [`crate::region::VietnamLoginGuard`].
    pub fn to_probe_transport(&self) -> ProbeTransport {
        match self {
            Self::Direct => ProbeTransport::Direct,
            Self::Proxy(profile) => ProbeTransport::Proxy {
                display_label: profile.name.clone(),
                proxy_url: profile.to_transport_url(),
            },
        }
    }

    /// Returns the assigned proxy ID if routed through a proxy.
    pub fn proxy_id(&self) -> Option<&str> {
        match self {
            Self::Direct => None,
            Self::Proxy(p) => Some(p.id.as_str()),
        }
    }
}

/// Global fallback policy when no proxy is bound to an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProxyRoutingPolicy {
    /// Fall back to direct connection when no proxy or global default is configured.
    #[default]
    AllowDirectFallback,
    /// Fail closed with [`crate::error::ErrorCode::ProxyPoolExhausted`] if no healthy proxy resolves.
    StrictProxyRequired,
}

/// Cross-subsystem proxy router contract consumed by pipelines, tools, and WebView launchers.
pub trait ProxyRouter: Send + Sync {
    /// Resolves the effective outbound transport for `account_id` (or global context when `None`).
    fn resolve_for_account(&self, account_id: Option<Uuid>) -> SamResult<ResolvedTransport>;

    /// Notifies the router that a request was dispatched so rotation counters stay accurate.
    fn record_request_dispatched(&self);

    /// Acquires an active in-flight lease for load balancing.
    fn acquire_lease(&self, proxy_id: &str);

    /// Releases a previously acquired in-flight lease.
    fn release_lease(&self, proxy_id: &str);
}
