//! Reqwest HTTP client factory applying proxy transport, VPN/system-proxy awareness, TLS, pooling, and auth settings.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Respect read-only OS/environment system proxies on Direct & LiveChallengeSession transports, key Direct client pool by active network fingerprint, and add build_fresh_client_for for stale keep-alive recovery.
//! - 1.0.2 (2026-12-15): Add build_live_session_client with extended TCP keep-alive and idle pooling for interactive 2FA sessions.
//! - 1.0.1 (2026-12-14): Use standard Chrome desktop User-Agent on Roblox HTTP transports to prevent false WAF challenges.
//! - 1.0.0 (2026-12-13): Initial ReqwestTransportFactory honoring timeouts, pool limits, TLS flags, SOCKS4/5, and Bearer headers.

use crate::error::{SamError, SamResult};
use crate::proxy::{ProxyAuthConfig, ProxyProfile, ResolvedTransport};
use crate::region::{current_network_fingerprint, detect_system_proxy};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Standard Chrome desktop User-Agent sent on Roblox HTTP transports.
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Builds and caches configured [`reqwest::Client`] instances per [`ResolvedTransport`].
pub struct ReqwestTransportFactory {
    default_timeout: Duration,
    respect_system_proxy: AtomicBool,
    cache: RwLock<HashMap<String, reqwest::Client>>,
}

impl ReqwestTransportFactory {
    /// Creates a new transport factory with a default request timeout in milliseconds.
    pub fn new(default_timeout_ms: u64) -> Self {
        Self {
            default_timeout: Duration::from_millis(default_timeout_ms.max(500)),
            respect_system_proxy: AtomicBool::new(true),
            cache: RwLock::new(HashMap::new()),
        }
    }

    /// Updates whether Direct connections respect read-only OS/environment system proxies.
    pub fn set_respect_system_proxy(&self, enabled: bool) {
        self.respect_system_proxy.store(enabled, Ordering::Relaxed);
        self.clear_cache();
    }

    /// Returns true if Direct connections respect read-only OS/environment system proxies.
    pub fn respects_system_proxy(&self) -> bool {
        self.respect_system_proxy.load(Ordering::Relaxed)
    }

    /// Returns a pooled [`reqwest::Client`] configured strictly for `transport`.
    pub fn client_for(&self, transport: &ResolvedTransport) -> SamResult<reqwest::Client> {
        let respect_sys = self.respects_system_proxy();
        let key = cache_key(transport, respect_sys);
        if let Ok(guard) = self.cache.read()
            && let Some(existing) = guard.get(&key)
        {
            return Ok(existing.clone());
        }

        let built = match transport {
            ResolvedTransport::Direct => self.build_direct_client(respect_sys, false, false)?,
            ResolvedTransport::Proxy(profile) => self.build_proxy_client(profile)?,
        };

        if let Ok(mut guard) = self.cache.write() {
            guard.insert(key, built.clone());
        }
        Ok(built)
    }

    /// Builds an uncached fresh [`reqwest::Client`] for `transport` (used when recovering from
    /// half-open idle keep-alive sockets after VPN switches or interactive 2FA pauses).
    pub fn build_fresh_client_for(&self, transport: &ResolvedTransport) -> SamResult<reqwest::Client> {
        let respect_sys = self.respects_system_proxy();
        match transport {
            ResolvedTransport::Direct => self.build_direct_client(respect_sys, false, true),
            ResolvedTransport::Proxy(profile) => self.build_proxy_client_inner(profile, false),
        }
    }

    /// Builds a dedicated persistent keep-alive [`reqwest::Client`] pinned to `transport`
    /// for interactive 2FA challenge sessions (respects active VPN/system proxy on Direct).
    pub fn build_live_session_client(&self, transport: &ResolvedTransport) -> SamResult<reqwest::Client> {
        let respect_sys = self.respects_system_proxy();
        match transport {
            ResolvedTransport::Direct => self.build_direct_client(respect_sys, true, false),
            ResolvedTransport::Proxy(profile) => self.build_proxy_client_inner(profile, true),
        }
    }

    /// Evicts cached HTTP clients (for example, after editing proxy credentials or VPN changes).
    pub fn clear_cache(&self) {
        if let Ok(mut guard) = self.cache.write() {
            guard.clear();
        }
    }

    fn build_direct_client(
        &self,
        respect_sys: bool,
        live_session: bool,
        force_proxy_probe: bool,
    ) -> SamResult<reqwest::Client> {
        let connect_timeout = self.default_timeout.min(Duration::from_secs(10));
        let req_timeout = if live_session {
            self.default_timeout.min(Duration::from_secs(15))
        } else {
            self.default_timeout
        };
        let mut builder = reqwest::Client::builder()
            .timeout(req_timeout)
            .connect_timeout(connect_timeout)
            .tcp_keepalive(Duration::from_secs(20))
            .pool_idle_timeout(Duration::from_secs(if live_session { 180 } else { 90 }))
            .pool_max_idle_per_host(if live_session { 8 } else { 4 })
            .user_agent(BROWSER_USER_AGENT);

        let sys_proxy = if respect_sys {
            detect_system_proxy(force_proxy_probe).proxy_url
        } else {
            None
        };
        if let Some(sys_url) = sys_proxy
            && let Ok(proxy) = reqwest::Proxy::all(&sys_url)
        {
            builder = builder.proxy(proxy);
        } else {
            builder = builder.no_proxy();
        }

        builder
            .build()
            .map_err(|err| SamError::network(format!("Failed to build direct HTTP client: {err}")))
    }

    fn build_proxy_client(&self, profile: &ProxyProfile) -> SamResult<reqwest::Client> {
        self.build_proxy_client_inner(profile, false)
    }

    fn build_proxy_client_inner(
        &self,
        profile: &ProxyProfile,
        force_keep_alive: bool,
    ) -> SamResult<reqwest::Client> {
        let transport_url = profile.to_transport_url();
        let proxy = reqwest::Proxy::all(transport_url.expose_secret())
            .map_err(|err| SamError::network(format!("Invalid proxy transport URI: {err}")))?;

        let connect_timeout = Duration::from_millis(profile.connect_timeout_ms.max(500));
        let read_timeout = Duration::from_millis(profile.read_timeout_ms.max(500));
        let use_keep_alive = force_keep_alive || profile.keep_alive;

        let mut builder = reqwest::Client::builder()
            .proxy(proxy)
            .connect_timeout(connect_timeout)
            .timeout(read_timeout)
            .pool_max_idle_per_host(if use_keep_alive {
                profile.max_connections.max(4)
            } else {
                0
            })
            .danger_accept_invalid_certs(!profile.verify_ssl)
            .user_agent(BROWSER_USER_AGENT);

        if use_keep_alive {
            builder = builder
                .tcp_keepalive(Duration::from_secs(30))
                .pool_idle_timeout(Duration::from_secs(if force_keep_alive { 300 } else { 120 }));
        } else {
            builder = builder.pool_idle_timeout(Duration::from_secs(0));
        }

        if let ProxyAuthConfig::BearerToken { header_name, token } = &profile.auth {
            let mut headers = HeaderMap::new();
            let key = header_name
                .as_deref()
                .unwrap_or("Proxy-Authorization")
                .parse::<HeaderName>()
                .map_err(|_| SamError::invalid_input("Invalid custom proxy header name"))?;
            let val = HeaderValue::from_str(&format!("Bearer {}", token.expose_secret()))
                .map_err(|_| SamError::invalid_input("Invalid proxy bearer token header value"))?;
            headers.insert(key, val);
            builder = builder.default_headers(headers);
        }

        builder
            .build()
            .map_err(|err| SamError::network(format!("Failed to build proxied HTTP client: {err}")))
    }
}

fn cache_key(transport: &ResolvedTransport, respect_sys: bool) -> String {
    match transport {
        ResolvedTransport::Direct => {
            format!("direct:{}", current_network_fingerprint(respect_sys, false))
        }
        ResolvedTransport::Proxy(profile) => {
            let raw = format!(
                "{}|{}|{}|{}|{}|{}|{}",
                profile.id,
                profile.to_transport_url().expose_secret(),
                profile.verify_ssl,
                profile.connect_timeout_ms,
                profile.read_timeout_ms,
                profile.max_connections,
                profile.keep_alive
            );
            blake3::hash(raw.as_bytes()).to_hex().to_string()
        }
    }
}
