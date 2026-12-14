//! Concurrent proxy health prober with accurate per-endpoint RTT timing and country detection.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial ProxyHealthProber measuring isolated per-endpoint RTT with semaphore concurrency.

use crate::CORE_VERSION;
use crate::error::{SamError, SamResult};
use crate::proxy::{ProxyAuthConfig, ProxyHealthState, ProxyProfile};
use chrono::{DateTime, Utc};
use reqwest::header::{HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// Structured result produced for each probed proxy server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyHealthReport {
    /// Target proxy identifier.
    pub proxy_id: String,
    /// Resulting online/offline state.
    pub state: ProxyHealthState,
    /// Detected public exit IP when online.
    pub exit_ip: Option<String>,
    /// Detected ISO 3166-1 alpha-2 country code when online.
    pub country_code: Option<String>,
    /// Accurate round-trip latency of the succeeding endpoint only, in milliseconds.
    pub latency_ms: Option<u64>,
    /// Redacted failure reason when offline.
    pub error: Option<String>,
    /// UTC timestamp when the probe completed.
    pub checked_at_utc: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
struct ProbePayload {
    #[serde(default)]
    success: Option<bool>,
    #[serde(default)]
    ip: Option<String>,
    #[serde(default)]
    country_code: Option<String>,
    #[serde(default)]
    country: Option<String>,
}

/// Probes one or many proxies concurrently using bounded semaphore workers.
pub struct ProxyHealthProber {
    probe_urls: Vec<String>,
    timeout: Duration,
    max_concurrency: usize,
}

impl ProxyHealthProber {
    /// Creates a new prober with ordered failover probe URLs, timeout, and concurrency cap.
    pub fn new(probe_urls: Vec<String>, timeout_ms: u64, max_concurrency: usize) -> Self {
        let urls = if probe_urls.is_empty() {
            vec![
                "https://ipwho.is/".to_owned(),
                "https://api.country.is/".to_owned(),
            ]
        } else {
            probe_urls
        };
        Self {
            probe_urls: urls,
            timeout: Duration::from_millis(timeout_ms.max(200)),
            max_concurrency: max_concurrency.max(1),
        }
    }

    /// Probes a single proxy, resetting the latency timer for each candidate endpoint independently.
    pub async fn probe_one(&self, profile: &ProxyProfile) -> ProxyHealthReport {
        let client = match self.build_probe_client(profile) {
            Ok(c) => c,
            Err(err) => {
                return ProxyHealthReport {
                    proxy_id: profile.id.clone(),
                    state: ProxyHealthState::Offline,
                    exit_ip: None,
                    country_code: None,
                    latency_ms: None,
                    error: Some(err.message().to_owned()),
                    checked_at_utc: Utc::now(),
                };
            }
        };

        let mut last_error = String::from("No probe endpoints configured");
        for endpoint in &self.probe_urls {
            // Reset clock strictly per endpoint so failed timeouts never inflate successful RTT.
            let started = Instant::now();
            match self.query_endpoint(&client, endpoint).await {
                Ok((exit_ip, country_code)) => {
                    let rtt_ms = started.elapsed().as_millis() as u64;
                    return ProxyHealthReport {
                        proxy_id: profile.id.clone(),
                        state: ProxyHealthState::Online,
                        exit_ip: Some(exit_ip),
                        country_code,
                        latency_ms: Some(rtt_ms),
                        error: None,
                        checked_at_utc: Utc::now(),
                    };
                }
                Err(err) => {
                    last_error = err.message().to_owned();
                }
            }
        }

        ProxyHealthReport {
            proxy_id: profile.id.clone(),
            state: ProxyHealthState::Offline,
            exit_ip: None,
            country_code: None,
            latency_ms: None,
            error: Some(last_error),
            checked_at_utc: Utc::now(),
        }
    }

    /// Probes all provided proxies concurrently without exceeding `max_concurrency`.
    pub async fn probe_batch(&self, profiles: &[ProxyProfile]) -> Vec<ProxyHealthReport> {
        let semaphore = Arc::new(Semaphore::new(self.max_concurrency));
        let mut handles = Vec::with_capacity(profiles.len());

        for profile in profiles.iter().cloned() {
            let permit_pool = Arc::clone(&semaphore);
            let urls = self.probe_urls.clone();
            let timeout = self.timeout;
            handles.push(tokio::spawn(async move {
                let _permit = permit_pool.acquire().await.ok();
                let worker = ProxyHealthProber {
                    probe_urls: urls,
                    timeout,
                    max_concurrency: 1,
                };
                worker.probe_one(&profile).await
            }));
        }

        let mut reports = Vec::with_capacity(profiles.len());
        for handle in handles {
            if let Ok(report) = handle.await {
                reports.push(report);
            }
        }
        reports
    }

    /// Applies a [`ProxyHealthReport`] onto its corresponding [`ProxyProfile`] in place.
    pub fn apply_report(profile: &mut ProxyProfile, report: &ProxyHealthReport) {
        profile.health_state = report.state;
        profile.exit_ip = report.exit_ip.clone();
        profile.country_code = report.country_code.clone();
        profile.latency_ms = report.latency_ms;
        profile.last_checked_utc = Some(report.checked_at_utc);
    }

    fn build_probe_client(&self, profile: &ProxyProfile) -> SamResult<reqwest::Client> {
        let transport_url = profile.to_transport_url();
        let proxy = reqwest::Proxy::all(transport_url.expose_secret())
            .map_err(|err| SamError::network(format!("Invalid proxy transport URI: {err}")))?;

        let effective_timeout = self
            .timeout
            .min(Duration::from_millis(profile.read_timeout_ms.max(200)));
        let connect_timeout = self
            .timeout
            .min(Duration::from_millis(profile.connect_timeout_ms.max(200)));

        let mut builder = reqwest::Client::builder()
            .proxy(proxy)
            .timeout(effective_timeout)
            .connect_timeout(connect_timeout)
            .danger_accept_invalid_certs(!profile.verify_ssl)
            .user_agent(format!("SAM/{CORE_VERSION}"));

        if let ProxyAuthConfig::BearerToken { header_name, token } = &profile.auth {
            let mut headers = reqwest::header::HeaderMap::new();
            let name = header_name
                .as_deref()
                .unwrap_or("Proxy-Authorization")
                .parse::<HeaderName>()
                .map_err(|_| SamError::invalid_input("Invalid proxy auth header name"))?;
            let value = HeaderValue::from_str(&format!("Bearer {}", token.expose_secret()))
                .map_err(|_| SamError::invalid_input("Invalid proxy bearer token header value"))?;
            headers.insert(name, value);
            builder = builder.default_headers(headers);
        }

        builder
            .build()
            .map_err(|err| SamError::network(format!("Failed to build proxy probe client: {err}")))
    }

    async fn query_endpoint(
        &self,
        client: &reqwest::Client,
        endpoint: &str,
    ) -> SamResult<(String, Option<String>)> {
        let response = client
            .get(endpoint)
            .send()
            .await
            .map_err(|err| SamError::network(format!("Proxy probe failed: {err}")))?;

        if !response.status().is_success() {
            return Err(SamError::network(format!(
                "Proxy probe returned HTTP {}",
                response.status().as_u16()
            )));
        }

        let payload: ProbePayload = response
            .json()
            .await
            .map_err(|err| SamError::network(format!("Invalid proxy probe JSON: {err}")))?;

        if payload.success == Some(false) {
            return Err(SamError::network("Proxy probe provider returned success=false"));
        }

        let ip = payload.ip.unwrap_or_else(|| "unknown".to_owned());
        let country = payload
            .country_code
            .or(payload.country)
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()));

        Ok((ip, country))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn measures_only_succeeding_endpoint_rtt_without_failed_timeout_inflation()
    -> Result<(), Box<dyn std::error::Error>> {
        let slow_primary = MockServer::start().await;
        let fast_fallback = MockServer::start().await;

        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(450))
                    .set_body_string(r#"{"ip":"1.1.1.1","country":"US"}"#),
            )
            .mount(&slow_primary)
            .await;

        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"ip":"128.199.4.5","country":"SG"}"#),
            )
            .mount(&fast_fallback)
            .await;

        // Direct reqwest client verifying isolated per-endpoint timing helper logic.
        let prober = ProxyHealthProber::new(
            vec![slow_primary.uri(), fast_fallback.uri()],
            220,
            4,
        );
        let direct_client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(220))
            .build()?;

        let mut measured_rtt = None;
        let mut country = None;
        for endpoint in &prober.probe_urls {
            let started = Instant::now();
            if let Ok((_, cc)) = prober.query_endpoint(&direct_client, endpoint).await {
                measured_rtt = Some(started.elapsed().as_millis() as u64);
                country = cc;
                break;
            }
        }

        assert_eq!(country.as_deref(), Some("SG"));
        // Must reflect only the fast local fallback (< 150ms), NOT 220ms+ primary timeout.
        assert!(measured_rtt.is_some_and(|ms| ms < 150));
        Ok(())
    }
}
