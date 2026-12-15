//! Multi-provider Geo-IP payload parsing and consensus resolution.
//!
//! Cross-checks secondary and tertiary cookie-free Geo-IP providers whenever the primary provider
//! reports Vietnam (`VN`) so outdated VPN GeoIP database entries or single-provider anomalies
//! do not falsely block users connected through non-Vietnam VPN tunnels.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Add build_geo_http_client helper to keep GeoIpProber compact and single-responsibility.
//! - 1.0.0 (2026-12-15): Initial multi-provider Geo-IP JSON parser (ipwho.is, api.country.is, api.ip.sb/geoip) and VN false-positive consensus resolver.

use crate::CORE_VERSION;
use crate::error::{SamError, SamResult};
use crate::region::{GeoIpObservation, ProbeTransport};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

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

/// Builds a cookie-free Geo-IP `reqwest::Client` applying optional system proxy, IPv4 binding,
/// or per-account proxy isolation.
pub fn build_geo_http_client(
    transport: &ProbeTransport,
    timeout: Duration,
    system_proxy_url: Option<&str>,
    bind_ipv4: bool,
) -> SamResult<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .user_agent(format!("SAM/{CORE_VERSION}"));

    match transport {
        ProbeTransport::Direct => {
            if let Some(sys_url) = system_proxy_url
                && let Ok(proxy) = reqwest::Proxy::all(sys_url)
            {
                builder = builder.proxy(proxy);
            } else {
                builder = builder.no_proxy();
                if bind_ipv4 {
                    builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
                }
            }
        }
        ProbeTransport::Proxy { proxy_url, .. } => {
            let proxy = reqwest::Proxy::all(proxy_url.expose_secret()).map_err(|err| {
                SamError::network(format!("Invalid proxy URL for Geo-IP probe: {err}"))
            })?;
            builder = builder.proxy(proxy);
        }
    }

    builder
        .build()
        .map_err(|err| SamError::network(format!("Failed to build Geo-IP HTTP client: {err}")))
}

/// Parses a JSON response body from `ipwho.is`, `api.country.is`, or `api.ip.sb/geoip`.
pub fn parse_geo_ip_json(body: &str, endpoint: &str) -> SamResult<GeoIpObservation> {
    let payload: GenericGeoPayload = serde_json::from_str(body)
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

/// Resolves a final [`GeoIpObservation`] from `primary` plus zero or more cross-check responses.
///
/// When `primary` reports `VN` while other providers report a non-VN country (for example `NL`
/// on a Netherlands VPN exit whose IP range has stale geolocation in one provider), consensus
/// prefers the verified non-VN country once non-VN observations outnumber `VN` or resolve IPv4
/// against an IPv6 leak.
pub fn resolve_geo_consensus(
    primary: GeoIpObservation,
    extras: Vec<GeoIpObservation>,
) -> GeoIpObservation {
    if !primary.country_code.eq_ignore_ascii_case("VN") || extras.is_empty() {
        return primary;
    }

    let mut all = Vec::with_capacity(1 + extras.len());
    all.push(primary.clone());
    all.extend(extras);

    let mut vn_count = 0usize;
    let mut non_vn_votes: HashMap<String, (usize, GeoIpObservation)> = HashMap::new();
    let primary_is_ipv6 = primary.exit_ip.contains(':');

    for obs in all {
        if obs.country_code.eq_ignore_ascii_case("VN") {
            vn_count += 1;
        } else {
            let code = obs.country_code.to_ascii_uppercase();
            non_vn_votes
                .entry(code)
                .and_modify(|(cnt, _)| *cnt += 1)
                .or_insert((1, obs));
        }
    }

    let best_non_vn = non_vn_votes
        .into_values()
        .max_by_key(|(cnt, obs)| (*cnt, !obs.exit_ip.contains(':')));

    if let Some((non_vn_count, obs)) = best_non_vn {
        let non_vn_is_ipv4 = !obs.exit_ip.contains(':');
        if non_vn_count >= vn_count || (primary_is_ipv6 && non_vn_is_ipv4) {
            return obs;
        }
    }

    primary
}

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

    fn obs(ip: &str, code: &str, provider: &str) -> GeoIpObservation {
        GeoIpObservation {
            exit_ip: ip.to_owned(),
            country_code: code.to_owned(),
            country_name: None,
            provider: provider.to_owned(),
        }
    }

    #[test]
    fn resolves_netherlands_vpn_when_primary_provider_has_stale_vn_entry() {
        let primary = obs("185.220.101.4", "VN", "https://ipwho.is/");
        let secondary = obs("185.220.101.4", "NL", "https://api.country.is/");
        let tertiary = obs("185.220.101.4", "NL", "https://api.ip.sb/geoip");
        let resolved = resolve_geo_consensus(primary, vec![secondary, tertiary]);
        assert_eq!(resolved.country_code, "NL");
    }

    #[test]
    fn prefers_ipv4_vpn_over_ipv6_isp_vn_leak() {
        let primary = obs("2402:800:6105::1", "VN", "https://ipwho.is/");
        let secondary = obs("185.220.101.4", "NL", "https://api.country.is/");
        let resolved = resolve_geo_consensus(primary, vec![secondary]);
        assert_eq!(resolved.country_code, "NL");
    }

    #[test]
    fn keeps_vn_when_providers_confirm_vietnam() {
        let primary = obs("14.161.22.99", "VN", "https://ipwho.is/");
        let secondary = obs("14.161.22.99", "VN", "https://api.country.is/");
        let resolved = resolve_geo_consensus(primary, vec![secondary]);
        assert_eq!(resolved.country_code, "VN");
    }
}
