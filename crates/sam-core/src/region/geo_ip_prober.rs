//! Cookie-free Geo-IP exit prober with primary/fallback failover and transport isolation.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task and decision tags from doc comments.
//! - 1.0.0 (2026-12-13): Initial GeoIpProber supporting Direct/Proxy transports, ipwho.is -> country.is failover, and blake3 cache.

use crate::CORE_VERSION;
use crate::config::ConfigRegistry;
use crate::error::{SamError, SamResult};
use crate::region::{GeoIpCache, GeoIpObservation};
use crate::security::SecretString;
use serde::Deserialize;
use std::sync::Arc;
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

#[derive(Debug, Deserialize)]
struct GenericGeoPayload {
    #[serde(default)]
    success: Option<bool>,
    #[serde(default)]
    ip: Option<String>,
    #[serde(default)]
    country_code: Option<String>,
    #[serde(default)]
    country: Option<String>,
}

/// Performs lightweight cookie-free Geo-IP lookups with automatic failover and caching.
pub struct GeoIpProber {
    primary_url: String,
    fallback_url: String,
    timeout: Duration,
    cache: Arc<GeoIpCache>,
}

impl GeoIpProber {
    /// Constructs a prober wired directly to [`ConfigRegistry`] values.
    pub fn from_config(config: &ConfigRegistry) -> SamResult<Self> {
        let primary = config.get_str("region.geo_ip_primary_url")?.to_owned();
        let fallback = config.get_str("region.geo_ip_fallback_url")?.to_owned();
        let timeout_ms = u64::try_from(config.get_i64("region.geo_ip_timeout_ms")?)
            .map_err(|_| SamError::config("Invalid region.geo_ip_timeout_ms"))?;
        let ttl_secs = u64::try_from(config.get_i64("region.geo_ip_cache_ttl_secs")?)
            .map_err(|_| SamError::config("Invalid region.geo_ip_cache_ttl_secs"))?;

        Ok(Self::new(primary, fallback, timeout_ms, ttl_secs))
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
            timeout: Duration::from_millis(timeout_ms.max(200)),
            cache: Arc::new(GeoIpCache::new(cache_ttl_secs)),
        }
    }

    /// Clears cached entry for `transport` so the next lookup hits live Geo-IP endpoints.
    pub fn invalidate_transport(&self, transport: &ProbeTransport) {
        self.cache.invalidate(&transport.cache_fingerprint());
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
        let fingerprint = transport.cache_fingerprint();
        if !force_refresh && let Some(cached) = self.cache.get(&fingerprint) {
            return Ok(cached);
        }

        let client = self.build_client(transport)?;
        let mut last_error = String::new();

        for endpoint in [&self.primary_url, &self.fallback_url] {
            match self.query_provider(&client, endpoint).await {
                Ok(observation) => {
                    self.cache.insert(&fingerprint, observation.clone());
                    return Ok(observation);
                }
                Err(err) => {
                    last_error = err.message().to_owned();
                }
            }
        }

        Err(SamError::geo_ip(format!(
            "All Geo-IP providers failed: {last_error}"
        )))
    }

    fn build_client(&self, transport: &ProbeTransport) -> SamResult<reqwest::Client> {
        let mut builder = reqwest::Client::builder()
            .timeout(self.timeout)
            .connect_timeout(self.timeout)
            .user_agent(format!("SAM/{CORE_VERSION}"));

        match transport {
            ProbeTransport::Direct => {
                builder = builder.no_proxy();
            }
            ProbeTransport::Proxy { proxy_url, .. } => {
                let proxy = reqwest::Proxy::all(proxy_url.expose_secret())
                    .map_err(|err| SamError::network(format!("Invalid proxy URL for Geo-IP probe: {err}")))?;
                builder = builder.proxy(proxy);
            }
        }

        builder
            .build()
            .map_err(|err| SamError::network(format!("Failed to build Geo-IP HTTP client: {err}")))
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

        let payload: GenericGeoPayload = response
            .json()
            .await
            .map_err(|err| SamError::geo_ip(format!("Invalid Geo-IP JSON response: {err}")))?;

        if payload.success == Some(false) {
            return Err(SamError::geo_ip("Geo-IP provider reported success=false"));
        }

        let (country_code, country_name) = extract_country(&payload)?;
        let exit_ip = payload.ip.unwrap_or_else(|| "unknown".to_owned());

        Ok(GeoIpObservation {
            exit_ip,
            country_code,
            country_name,
            provider: endpoint.to_owned(),
        })
    }
}

/// Handles both `ipwho.is` (`country_code` + `country` name) and `api.country.is` (`country` = ISO code).
fn extract_country(payload: &GenericGeoPayload) -> SamResult<(String, Option<String>)> {
    if let Some(code) = payload
        .country_code
        .as_deref()
        .map(str::trim)
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        return Ok((code.to_ascii_uppercase(), payload.country.clone()));
    }

    if let Some(code) = payload
        .country
        .as_deref()
        .map(str::trim)
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        return Ok((code.to_ascii_uppercase(), None));
    }

    Err(SamError::geo_ip(
        "Geo-IP payload did not include a valid 2-letter country code",
    ))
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
