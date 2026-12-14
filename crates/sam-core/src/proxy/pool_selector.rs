//! Fail-closed proxy pool selector implementing six live selection strategies.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial ProxyPoolSelector with RoundRobin, LowestLatency, LeastActiveLeases, Random, StickyAccount, and NonVietnamPreferred.

use crate::error::{SamError, SamResult};
use crate::proxy::{PoolSelectionAlgorithm, ProxyHealthState, ProxyPoolConfig, ProxyProfile};
use rand::Rng;
use rand::rngs::OsRng;
use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

/// Selects healthy upstream proxies from a pool while tracking live in-flight lease load.
pub struct ProxyPoolSelector {
    round_robin_cursor: AtomicUsize,
    active_leases: RwLock<HashMap<String, usize>>,
}

impl ProxyPoolSelector {
    /// Creates a new pool selector with empty lease counters.
    pub fn new() -> Self {
        Self {
            round_robin_cursor: AtomicUsize::new(0),
            active_leases: RwLock::new(HashMap::new()),
        }
    }

    /// Increments the active in-flight lease counter for `proxy_id`.
    pub fn acquire_lease(&self, proxy_id: &str) {
        if let Ok(mut guard) = self.active_leases.write() {
            *guard.entry(proxy_id.to_owned()).or_insert(0) += 1;
        }
    }

    /// Decrements the active in-flight lease counter for `proxy_id`.
    pub fn release_lease(&self, proxy_id: &str) {
        if let Ok(mut guard) = self.active_leases.write()
            && let Some(count) = guard.get_mut(proxy_id)
        {
            *count = count.saturating_sub(1);
        }
    }

    /// Returns the current in-flight lease count for `proxy_id`.
    pub fn active_lease_count(&self, proxy_id: &str) -> usize {
        self.active_leases
            .read()
            .ok()
            .and_then(|guard| guard.get(proxy_id).copied())
            .unwrap_or(0)
    }

    /// Selects a single proxy from `pool` according to its configured algorithm.
    ///
    /// Fails closed with [`crate::error::ErrorCode::ProxyPoolExhausted`] if zero healthy
    /// proxies remain — never falls back to an `Offline` proxy or leaks a direct connection.
    pub fn select<'a>(
        &self,
        pool: &ProxyPoolConfig,
        profiles: &'a HashMap<String, ProxyProfile>,
        account_id: Option<Uuid>,
        pool_bindings: &HashMap<String, usize>,
        rotation_epoch: u64,
    ) -> SamResult<&'a ProxyProfile> {
        let candidates: Vec<&'a ProxyProfile> = pool
            .proxy_ids
            .iter()
            .filter_map(|id| profiles.get(id))
            .filter(|profile| {
                if pool.strict_online_only {
                    profile.health_state == ProxyHealthState::Online
                } else {
                    profile.health_state != ProxyHealthState::Offline
                }
            })
            .collect();

        if candidates.is_empty() {
            return Err(SamError::proxy_pool_exhausted(format!(
                "Proxy pool '{}' has zero available healthy proxies",
                pool.name
            )));
        }

        let chosen = match pool.algorithm {
            PoolSelectionAlgorithm::RoundRobin => {
                let cursor = self.round_robin_cursor.fetch_add(1, Ordering::Relaxed);
                candidates[(cursor.wrapping_add(rotation_epoch as usize)) % candidates.len()]
            }
            PoolSelectionAlgorithm::LowestLatency => {
                select_lowest_latency(&candidates).unwrap_or(candidates[0])
            }
            PoolSelectionAlgorithm::LeastActiveLeases => {
                self.select_least_loaded(&candidates, pool_bindings)
            }
            PoolSelectionAlgorithm::Random => {
                let idx = OsRng.gen_range(0..candidates.len());
                candidates[idx]
            }
            PoolSelectionAlgorithm::StickyAccount => {
                let seed = account_id.map_or_else(|| "anonymous".to_owned(), |u| u.to_string());
                let digest = blake3::hash(format!("{seed}:{rotation_epoch}").as_bytes());
                let bytes = digest.as_bytes();
                let hash_val = u64::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ]);
                candidates[(hash_val as usize) % candidates.len()]
            }
            PoolSelectionAlgorithm::NonVietnamPreferred => {
                let non_vn: Vec<&'a ProxyProfile> = candidates
                    .iter()
                    .copied()
                    .filter(|p| {
                        !p.country_code
                            .as_deref()
                            .is_some_and(|cc| cc.eq_ignore_ascii_case("VN"))
                    })
                    .collect();
                if non_vn.is_empty() {
                    select_lowest_latency(&candidates).unwrap_or(candidates[0])
                } else {
                    select_lowest_latency(&non_vn).unwrap_or(non_vn[0])
                }
            }
        };

        Ok(chosen)
    }

    fn select_least_loaded<'a>(
        &self,
        candidates: &[&'a ProxyProfile],
        pool_bindings: &HashMap<String, usize>,
    ) -> &'a ProxyProfile {
        let leases_guard = self.active_leases.read().ok();
        let mut best = candidates[0];
        let mut best_load = usize::MAX;

        for &candidate in candidates {
            let inflight = leases_guard
                .as_ref()
                .and_then(|m| m.get(&candidate.id).copied())
                .unwrap_or(0);
            let bound = pool_bindings.get(&candidate.id).copied().unwrap_or(0);
            let total_load = inflight.saturating_add(bound);
            if total_load < best_load {
                best_load = total_load;
                best = candidate;
            }
        }
        best
    }
}

impl Default for ProxyPoolSelector {
    fn default() -> Self {
        Self::new()
    }
}

fn select_lowest_latency<'a>(candidates: &[&'a ProxyProfile]) -> Option<&'a ProxyProfile> {
    candidates
        .iter()
        .copied()
        .min_by_key(|p| p.latency_ms.unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::proxy::{ProxyRotationPolicy, ProxyScheme};

    fn make_proxy(id: &str, state: ProxyHealthState, latency: u64, cc: &str) -> ProxyProfile {
        let mut p = ProxyProfile::new(ProxyScheme::Socks5, format!("{id}.example"), 1080);
        p.id = id.to_owned();
        p.health_state = state;
        p.latency_ms = Some(latency);
        p.country_code = Some(cc.to_owned());
        p
    }

    #[test]
    fn distributes_least_active_leases_and_fails_closed_when_all_offline()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut profiles = HashMap::new();
        profiles.insert("p1".to_owned(), make_proxy("p1", ProxyHealthState::Online, 40, "VN"));
        profiles.insert("p2".to_owned(), make_proxy("p2", ProxyHealthState::Online, 65, "SG"));

        let pool = ProxyPoolConfig {
            id: "pool-1".to_owned(),
            name: "Main Pool".to_owned(),
            algorithm: PoolSelectionAlgorithm::LeastActiveLeases,
            proxy_ids: vec!["p1".to_owned(), "p2".to_owned()],
            rotation: ProxyRotationPolicy::Static,
            strict_online_only: true,
        };

        let selector = ProxyPoolSelector::new();
        let bindings = HashMap::new();

        let first = selector.select(&pool, &profiles, None, &bindings, 0)?;
        assert_eq!(first.id, "p1");
        selector.acquire_lease("p1");

        // Second selection must pick p2 because p1 now has 1 active lease.
        let second = selector.select(&pool, &profiles, None, &bindings, 0)?;
        assert_eq!(second.id, "p2");

        // NonVietnamPreferred must select SG even though VN has lower latency.
        let mut non_vn_pool = pool.clone();
        non_vn_pool.algorithm = PoolSelectionAlgorithm::NonVietnamPreferred;
        let preferred = selector.select(&non_vn_pool, &profiles, None, &bindings, 0)?;
        assert_eq!(preferred.id, "p2");

        // When 100% of proxies are Offline, selector MUST fail closed with ProxyPoolExhausted.
        for profile in profiles.values_mut() {
            profile.health_state = ProxyHealthState::Offline;
        }
        let err = selector
            .select(&pool, &profiles, None, &bindings, 0)
            .err()
            .ok_or("expected exhaustion error")?;
        assert_eq!(err.code(), ErrorCode::ProxyPoolExhausted);
        Ok(())
    }
}
