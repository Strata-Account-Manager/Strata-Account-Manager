//! `blake3`-keyed TTL cache for exit-IP country lookups.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task and decision tags from module docs.
//! - 1.0.0 (2026-12-13): Initial thread-safe GeoIpCache keyed by blake3 transport fingerprint.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};

/// Normalized result returned by a cookie-free Geo-IP provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoIpObservation {
    /// Observed public exit IP address (IPv4 or IPv6).
    pub exit_ip: String,
    /// ISO 3166-1 alpha-2 uppercase country code (e.g., `"VN"`, `"SG"`, `"US"`).
    pub country_code: String,
    /// Human-readable English country name when supplied by the provider.
    pub country_name: Option<String>,
    /// Name or host of the Geo-IP provider that answered the probe.
    pub provider: String,
}

struct CachedGeoEntry {
    observation: GeoIpObservation,
    expires_at: Instant,
}

/// Thread-safe TTL cache mapping `blake3(transport_fingerprint)` to [`GeoIpObservation`].
pub struct GeoIpCache {
    ttl: Duration,
    entries: RwLock<HashMap<[u8; 32], CachedGeoEntry>>,
}

impl GeoIpCache {
    /// Creates a new cache with the specified entry lifetime in seconds.
    pub fn new(ttl_secs: u64) -> Self {
        Self {
            ttl: Duration::from_secs(ttl_secs.max(1)),
            entries: RwLock::new(HashMap::new()),
        }
    }

    /// Computes the deterministic `blake3` fingerprint key for a transport descriptor string.
    pub fn fingerprint_key(transport_fingerprint: &str) -> [u8; 32] {
        *blake3::hash(transport_fingerprint.as_bytes()).as_bytes()
    }

    /// Returns a fresh cached observation if present and not expired.
    pub fn get(&self, transport_fingerprint: &str) -> Option<GeoIpObservation> {
        let key = Self::fingerprint_key(transport_fingerprint);
        let guard = self.entries.read().ok()?;
        let entry = guard.get(&key)?;
        if Instant::now() < entry.expires_at {
            Some(entry.observation.clone())
        } else {
            None
        }
    }

    /// Inserts or refreshes a cached observation for `transport_fingerprint`.
    pub fn insert(&self, transport_fingerprint: &str, observation: GeoIpObservation) {
        let key = Self::fingerprint_key(transport_fingerprint);
        if let Ok(mut guard) = self.entries.write() {
            guard.insert(
                key,
                CachedGeoEntry {
                    observation,
                    expires_at: Instant::now() + self.ttl,
                },
            );
        }
    }

    /// Evicts the cached entry for a single transport fingerprint (e.g., on Re-check).
    pub fn invalidate(&self, transport_fingerprint: &str) {
        let key = Self::fingerprint_key(transport_fingerprint);
        if let Ok(mut guard) = self.entries.write() {
            guard.remove(&key);
        }
    }

    /// Clears all cached Geo-IP records (e.g., after network interface or VPN switch).
    pub fn invalidate_all(&self) {
        if let Ok(mut guard) = self.entries.write() {
            guard.clear();
        }
    }
}
