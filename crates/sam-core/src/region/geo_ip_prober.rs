//! Cookie-free Geo-IP exit prober with VPN/system-proxy awareness, IPv4 preference, and multi-provider consensus.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Respect read-only OS/environment system proxies on Direct connections, prefer IPv4 sockets against ISP IPv6 leaks, key cache by active network fingerprint, and cross-check secondary/tertiary providers when VN is reported.
//! - 1.0.1 (2026-12-13): Remove internal task and decision tags from doc comments.
//! - 1.0.0 (2026-12-13): Initial GeoIpProber supporting Direct/Proxy transports, ipwho.is -> country.is failover, and blake3 cache.

use crate::config::ConfigRegistry;
use crate::error::{SamError, SamResult};
use crate::region::geo_ip_consensus::{
    build_geo_http_client, parse_geo_ip_json, resolve_geo_consensus,
};
use crate::region::network_fingerprint::{current_network_fingerprint, detect_system_proxy};
use crate::region::{GeoIpCache, GeoIpObservation};
use crate::security::SecretString;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Effective outbound transport evaluated by [`GeoIpProber`] and [`crate::region::VietnamLoginGuard`].
#[derive(Debug, Clone)]
pub enum ProbeTransport {
    /// Direct host network connection without a proxy.
    Direct,
    /// Per-account or session proxy connection (supports HTTP/HTTPS/SOCKS4/SOCKS5).
    Proxy {
        /// Safe human-readable proxy display label (must NOT contain credentials).
        display_label: String,
        /// Full proxy URL including optional authentication, wrapped in [`SecretString`].
        proxy_url: SecretString,
    },
}

impl ProbeTransport {
    /// Returns a deterministic fingerprint string hashed by [`GeoIpCache`].
    pub fn cache_fingerprint(&self) -> String {
        match self {
            Self::Direct => "direct".to_owned(),
            Self::Proxy { proxy_url, .. } => format!("proxy:{}", proxy_url.expose_secret()),
        }
    }

    /// Returns a secret-free connection mode label safe for UI modals and logs.
    pub fn display_mode(&self) -> String {
        match self {
            Self::Direct => "Direct".to_owned(),
            Self::Proxy { display_label, .. } => format!("Proxy ({display_label})"),
        }
    }
}

/// Performs lightweight cookie-free Geo-IP lookups with automatic failover, consensus, and caching.
pub struct GeoIpProber {
    primary_url: String,
    fallback_url: String,
    tertiary_url: Option<String>,
    timeout: Duration,
    cache: Arc<GeoIpCache>,
    respect_system_proxy: AtomicBool,
    prefer_ipv4: bool,
}

impl GeoIpProber {
    /// Constructs a prober wired directly to [`ConfigRegistry`] values.
    pub fn from_config(config: &ConfigRegistry) -> SamResult<Self> {
        let primary = config.get_str("region.geo_ip_primary_url")?.to_owned();
        let fallback = config.get_str("region.geo_ip_fallback_url")?.to_owned();
        let tertiary = config
            .get_str("region.geo_ip_tertiary_url")
            .ok()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let timeout_ms = u64::try_from(config.get_i64("region.geo_ip_timeout_ms")?)
            .map_err(|_| SamError::config("Invalid region.geo_ip_timeout_ms"))?;
        let ttl_secs = u64::try_from(config.get_i64("region.geo_ip_cache_ttl_secs")?)
            .map_err(|_| SamError::config("Invalid region.geo_ip_cache_ttl_secs"))?;
        let respect_sys = config.get_bool("network.respect_system_proxy").unwrap_or(true);
        let prefer_v4 = config.get_bool("region.geo_ip_prefer_ipv4").unwrap_or(true);

        Ok(Self {
            primary_url: primary,
            fallback_url: fallback,
            tertiary_url: tertiary,
            timeout: Duration::from_millis(timeout_ms.max(200)),
            cache: Arc::new(GeoIpCache::new(ttl_secs)),
            respect_system_proxy: AtomicBool::new(respect_sys),
            prefer_ipv4: prefer_v4,
        })
    }

    /// Constructs a prober with explicit provider URLs, timeout, and cache TTL.
    pub fn new(
        primary_url: impl Into<String>,
        fallback_url: impl Into<String>,
        timeout_ms: u64,
        cache_ttl_secs: u64,
    ) -> Self {
        Self {
            primary_url: primary_url.into(),
            fallback_url: fallback_url.into(),
            tertiary_url: None,
            timeout: Duration::from_millis(timeout_ms.max(200)),
            cache: Arc::new(GeoIpCache::new(cache_ttl_secs)),
            respect_system_proxy: AtomicBool::new(true),
            prefer_ipv4: true,
        }
    }

    /// Configures an optional tertiary provider URL for multi-provider VN consensus checks.
    pub fn with_tertiary_url(mut self, url: impl Into<String>) -> Self {
        let s = url.into();
        self.tertiary_url = if s.trim().is_empty() { None } else { Some(s) };
        self
    }

    /// Updates whether Direct Geo-IP probes respect OS/environment system proxies and clears cache.
    pub fn set_respect_system_proxy(&self, enabled: bool) {
        self.respect_system_proxy.store(enabled, Ordering::Relaxed);
        self.cache.invalidate_all();
    }

    /// Returns whether Direct Geo-IP probes respect OS/environment system proxies.
    pub fn respects_system_proxy(&self) -> bool {
        self.respect_system_proxy.load(Ordering::Relaxed)
    }

    /// Returns the human-readable connection mode including detected System Proxy state.
    pub fn display_mode_for(&self, transport: &ProbeTransport) -> String {
        match transport {
            ProbeTransport::Direct => {
                if self.respects_system_proxy() && detect_system_proxy(false).proxy_url.is_some() {
                    "Direct (System Proxy)".to_owned()
                } else {
                    "Direct".to_owned()
                }
            }
            ProbeTransport::Proxy { .. } => transport.display_mode(),
        }
    }

    /// Clears cached entry for `transport` so the next lookup hits live Geo-IP endpoints.
    pub fn invalidate_transport(&self, transport: &ProbeTransport) {
        match transport {
            ProbeTransport::Direct => self.cache.invalidate_all(),
            ProbeTransport::Proxy { .. } => self.cache.invalidate(&transport.cache_fingerprint()),
        }
    }

    /// Clears all cached Geo-IP observations.
    pub fn invalidate_all(&self) {
        self.cache.invalidate_all();
    }

    /// Probes exit IP and ISO country code through `transport`, consulting cache unless `force_refresh` is true.
    pub async fn probe(
        &self,
        transport: &ProbeTransport,
        force_refresh: bool,
    ) -> SamResult<GeoIpObservation> {
        let respect_sys = self.respects_system_proxy();
        let fingerprint = match transport {
            ProbeTransport::Direct => {
                format!("direct:{}", current_network_fingerprint(respect_sys, force_refresh))
            }
            ProbeTransport::Proxy { .. } => transport.cache_fingerprint(),
        };
        if !force_refresh && let Some(cached) = self.cache.get(&fingerprint) {
            return Ok(cached);
        }

        let sys_proxy = match transport {
            ProbeTransport::Direct if respect_sys => detect_system_proxy(force_refresh).proxy_url,
            _ => None,
        };
        let use_v4 = matches!(transport, ProbeTransport::Direct)
            && sys_proxy.is_none()
            && self.prefer_ipv4
            && !cfg!(test);
        let primary_client =
            build_geo_http_client(transport, self.timeout, sys_proxy.as_deref(), use_v4)?;
        let fallback_client = if use_v4 {
            build_geo_http_client(transport, self.timeout, None, false).ok()
        } else {
            None
        };

        let mut endpoints: Vec<&str> = vec![self.primary_url.as_str()];
        if self.fallback_url != self.primary_url {
            endpoints.push(self.fallback_url.as_str());
        }
        if let Some(ref third) = self.tertiary_url
            && !endpoints.contains(&third.as_str())
        {
            endpoints.push(third.as_str());
        }

        let mut last_error = String::new();
        let mut winner: Option<(usize, GeoIpObservation)> = None;
        for (idx, endpoint) in endpoints.iter().enumerate() {
            match self
                .query_with_v4_fallback(&primary_client, fallback_client.as_ref(), endpoint)
                .await
            {
                Ok(obs) => {
                    winner = Some((idx, obs));
                    break;
                }
                Err(err) => {
                    last_error = err.message().to_owned();
                }
            }
        }

        let Some((winner_idx, first_obs)) = winner else {
            return Err(SamError::geo_ip(format!(
                "All Geo-IP providers failed: {last_error}"
            )));
        };

        let final_obs = if first_obs.country_code.eq_ignore_ascii_case("VN")
            && endpoints.len() > winner_idx + 1
        {
            let mut extras = Vec::new();
            for ep in &endpoints[(winner_idx + 1)..] {
                if let Ok(extra) = self
                    .query_with_v4_fallback(&primary_client, fallback_client.as_ref(), ep)
                    .await
                {
                    extras.push(extra);
                }
            }
            resolve_geo_consensus(first_obs, extras)
        } else {
            first_obs
        };

        self.cache.insert(&fingerprint, final_obs.clone());
        Ok(final_obs)
    }

    async fn query_with_v4_fallback(
        &self,
        primary: &reqwest::Client,
        fallback: Option<&reqwest::Client>,
        endpoint: &str,
    ) -> SamResult<GeoIpObservation> {
        match self.query_provider(primary, endpoint).await {
            Ok(obs) => Ok(obs),
            Err(first_err) => {
                if let Some(dual_stack) = fallback {
                    self.query_provider(dual_stack, endpoint)
                        .await
                        .map_err(|_| first_err)
                } else {
                    Err(first_err)
                }
            }
        }
    }

    async fn query_provider(
        &self,
        client: &reqwest::Client,
        endpoint: &str,
    ) -> SamResult<GeoIpObservation> {
        let response = client
            .get(endpoint)
            .send()
            .await
            .map_err(|err| SamError::geo_ip(format!("Geo-IP request error: {err}")))?;

        if !response.status().is_success() {
            return Err(SamError::geo_ip(format!(
                "Geo-IP provider returned HTTP {}",
                response.status().as_u16()
            )));
        }

        let text = response
            .text()
            .await
            .map_err(|err| SamError::geo_ip(format!("Failed reading Geo-IP response body: {err}")))?;
        parse_geo_ip_json(&text, endpoint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn probes_primary_falls_back_on_timeout_and_hits_cache()
    -> Result<(), Box<dyn std::error::Error>> {
        let primary = MockServer::start().await;
        let fallback = MockServer::start().await;

        // Primary delays longer than timeout -> must fail over to fallback.
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(600))
                    .set_body_string(r#"{"success":true,"ip":"1.1.1.1","country_code":"US"}"#),
            )
            .mount(&primary)
            .await;

        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"ip":"113.190.1.2","country":"VN"}"#),
            )
            .expect(1)
            .mount(&fallback)
            .await;

        let prober = GeoIpProber::new(primary.uri(), fallback.uri(), 250, 300);
        let first = prober.probe(&ProbeTransport::Direct, false).await?;
        assert_eq!(first.country_code, "VN");
        assert_eq!(first.exit_ip, "113.190.1.2");

        // Second lookup must hit blake3 cache (fallback mock expects exactly 1 hit).
        let second = prober.probe(&ProbeTransport::Direct, false).await?;
        assert_eq!(second, first);
        Ok(())
    }
}
