//! Per-account proxy routing resolver enforcing deterministic precedence and strict isolation.
//!
//! Precedence order:
//! `Dedicated > BatchOverride > Pool > Shared > GlobalDefault > Direct (or fail-closed)`.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Add remove_profile() so deleting a proxy purges routing state, pool references, and stale assignments cleanly.
//! - 1.0.1 (2026-12-13): Extract ProxyRouter trait and transport types into proxy/router_contract.rs.
//! - 1.0.0 (2026-12-13): Initial ProxyRouter trait and thread-safe ProxyAssignmentResolver.

use crate::error::{SamError, SamResult};
use crate::proxy::{
    DedicatedCollision, DedicatedCollisionVerifier, ProxyAssignment, ProxyAssignmentMode,
    ProxyHealthState, ProxyPoolConfig, ProxyPoolSelector, ProxyProfile, ProxyRotationPolicy,
    ProxyRotationTracker, ProxyRouter, ProxyRoutingPolicy, ResolvedTransport,
};
use std::collections::HashMap;
use std::sync::RwLock;
use uuid::Uuid;

#[derive(Default)]
struct RoutingState {
    profiles: HashMap<String, ProxyProfile>,
    pools: HashMap<String, ProxyPoolConfig>,
    assignments: HashMap<Uuid, ProxyAssignment>,
    batch_override_proxy_id: Option<String>,
    batch_override_pool_id: Option<String>,
    default_proxy_id: Option<String>,
    policy: ProxyRoutingPolicy,
    global_rotation_policy: ProxyRotationPolicy,
}

/// Thread-safe proxy routing table enforcing collision checks, pool selection, and rotation.
pub struct ProxyAssignmentResolver {
    state: RwLock<RoutingState>,
    selector: ProxyPoolSelector,
    rotation_tracker: ProxyRotationTracker,
}

impl ProxyAssignmentResolver {
    /// Creates an empty resolver with the specified global fallback policy.
    pub fn new(policy: ProxyRoutingPolicy) -> Self {
        Self {
            state: RwLock::new(RoutingState {
                policy,
                ..RoutingState::default()
            }),
            selector: ProxyPoolSelector::new(),
            rotation_tracker: ProxyRotationTracker::new(),
        }
    }

    /// Registers or updates a [`ProxyProfile`] in the routing table.
    pub fn upsert_profile(&self, profile: ProxyProfile) -> SamResult<()> {
        let mut guard = self
            .state
            .write()
            .map_err(|_| SamError::internal("Proxy resolver state lock was poisoned"))?;
        guard.profiles.insert(profile.id.clone(), profile);
        Ok(())
    }

    /// Removes a [`ProxyProfile`] and purges any stale assignments or pool/default references.
    pub fn remove_profile(&self, proxy_id: &str) -> SamResult<bool> {
        let mut guard = self
            .state
            .write()
            .map_err(|_| SamError::internal("Proxy resolver state lock was poisoned"))?;
        let existed = guard.profiles.remove(proxy_id).is_some();
        if guard.default_proxy_id.as_deref() == Some(proxy_id) { guard.default_proxy_id = None; }
        if guard.batch_override_proxy_id.as_deref() == Some(proxy_id) { guard.batch_override_proxy_id = None; }
        for pool in guard.pools.values_mut() { pool.proxy_ids.retain(|id| id != proxy_id); }
        guard.assignments.retain(|_, a| a.proxy_id.as_deref() != Some(proxy_id));
        Ok(existed)
    }

    /// Registers or updates a [`ProxyPoolConfig`].
    pub fn upsert_pool(&self, pool: ProxyPoolConfig) -> SamResult<()> {
        let mut guard = self
            .state
            .write()
            .map_err(|_| SamError::internal("Proxy resolver state lock was poisoned"))?;
        guard.pools.insert(pool.id.clone(), pool);
        Ok(())
    }

    /// Configures the global default proxy ID used when an account has no explicit assignment.
    pub fn set_default_proxy(&self, proxy_id: Option<String>) -> SamResult<()> {
        let mut guard = self
            .state
            .write()
            .map_err(|_| SamError::internal("Proxy resolver state lock was poisoned"))?;
        guard.default_proxy_id = proxy_id;
        Ok(())
    }

    /// Configures a temporary batch-level proxy or pool override (applied below Dedicated).
    pub fn set_batch_override(
        &self,
        proxy_id: Option<String>,
        pool_id: Option<String>,
    ) -> SamResult<()> {
        let mut guard = self
            .state
            .write()
            .map_err(|_| SamError::internal("Proxy resolver state lock was poisoned"))?;
        guard.batch_override_proxy_id = proxy_id;
        guard.batch_override_pool_id = pool_id;
        Ok(())
    }

    /// Validates and commits a batch of per-account proxy assignments atomically.
    pub fn apply_assignments_batch(
        &self,
        pending: Vec<ProxyAssignment>,
        allow_collision_override: bool,
    ) -> SamResult<Vec<DedicatedCollision>> {
        let mut guard = self
            .state
            .write()
            .map_err(|_| SamError::internal("Proxy resolver state lock was poisoned"))?;
        let existing: Vec<ProxyAssignment> = guard.assignments.values().cloned().collect();
        let collisions = DedicatedCollisionVerifier::verify_batch(
            &existing,
            &pending,
            &guard.profiles,
            allow_collision_override,
        )?;
        for assignment in pending {
            guard.assignments.insert(assignment.account_id, assignment);
        }
        Ok(collisions)
    }

    /// Records completion of a batch account for `PerAccounts` rotation policies.
    pub fn record_batch_account_processed(&self) {
        if let Ok(guard) = self.state.read() {
            let _ = self
                .rotation_tracker
                .record_account(guard.global_rotation_policy);
        }
    }

    fn resolve_profile_by_id(state: &RoutingState, proxy_id: &str) -> SamResult<ProxyProfile> {
        let profile = state.profiles.get(proxy_id).ok_or_else(|| {
            SamError::proxy_pool_exhausted(format!("Assigned proxy '{proxy_id}' no longer exists"))
        })?;
        if profile.health_state == ProxyHealthState::Offline {
            return Err(SamError::proxy_pool_exhausted(format!(
                "Assigned proxy '{}' is offline",
                profile.name
            )));
        }
        Ok(profile.clone())
    }

    fn resolve_pool(
        &self,
        state: &RoutingState,
        pool_id: &str,
        account_id: Option<Uuid>,
    ) -> SamResult<ProxyProfile> {
        let pool = state.pools.get(pool_id).ok_or_else(|| {
            SamError::proxy_pool_exhausted(format!("Assigned proxy pool '{pool_id}' no longer exists"))
        })?;
        let mut bindings: HashMap<String, usize> = HashMap::new();
        for assignment in state.assignments.values() {
            if let Some(pid) = &assignment.proxy_id {
                *bindings.entry(pid.clone()).or_insert(0) += 1;
            }
        }
        let epoch = self.rotation_tracker.current_epoch(pool.rotation);
        let selected =
            self.selector
                .select(pool, &state.profiles, account_id, &bindings, epoch)?;
        Ok(selected.clone())
    }
}

impl ProxyRouter for ProxyAssignmentResolver {
    fn resolve_for_account(&self, account_id: Option<Uuid>) -> SamResult<ResolvedTransport> {
        let guard = self
            .state
            .read()
            .map_err(|_| SamError::internal("Proxy resolver state lock was poisoned"))?;

        let assignment = account_id.and_then(|id| guard.assignments.get(&id));

        if let Some(asm) = assignment
            && asm.mode == ProxyAssignmentMode::Dedicated
            && let Some(proxy_id) = &asm.proxy_id
        {
            return Ok(ResolvedTransport::Proxy(Self::resolve_profile_by_id(
                &guard, proxy_id,
            )?));
        }

        if let Some(proxy_id) = &guard.batch_override_proxy_id {
            return Ok(ResolvedTransport::Proxy(Self::resolve_profile_by_id(
                &guard, proxy_id,
            )?));
        }
        if let Some(pool_id) = &guard.batch_override_pool_id {
            return Ok(ResolvedTransport::Proxy(self.resolve_pool(
                &guard, pool_id, account_id,
            )?));
        }

        if let Some(asm) = assignment {
            match asm.mode {
                ProxyAssignmentMode::Pool => {
                    if let Some(pool_id) = &asm.pool_id {
                        return Ok(ResolvedTransport::Proxy(self.resolve_pool(
                            &guard, pool_id, account_id,
                        )?));
                    }
                }
                ProxyAssignmentMode::Shared => {
                    if let Some(proxy_id) = &asm.proxy_id {
                        return Ok(ResolvedTransport::Proxy(Self::resolve_profile_by_id(
                            &guard, proxy_id,
                        )?));
                    }
                }
                ProxyAssignmentMode::Dedicated | ProxyAssignmentMode::None => {}
            }
        }

        if let Some(default_id) = &guard.default_proxy_id {
            return Ok(ResolvedTransport::Proxy(Self::resolve_profile_by_id(
                &guard, default_id,
            )?));
        }

        match guard.policy {
            ProxyRoutingPolicy::AllowDirectFallback => Ok(ResolvedTransport::Direct),
            ProxyRoutingPolicy::StrictProxyRequired => Err(SamError::proxy_pool_exhausted(
                "Strict proxy mode is enabled and no proxy is assigned for this account",
            )),
        }
    }

    fn record_request_dispatched(&self) {
        if let Ok(guard) = self.state.read() {
            let _ = self
                .rotation_tracker
                .record_request(guard.global_rotation_policy);
        }
    }

    fn acquire_lease(&self, proxy_id: &str) {
        self.selector.acquire_lease(proxy_id);
    }

    fn release_lease(&self, proxy_id: &str) {
        self.selector.release_lease(proxy_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::proxy::ProxyScheme;

    #[test]
    fn enforces_precedence_and_fail_closed_strict_mode() -> Result<(), Box<dyn std::error::Error>> {
        let resolver = ProxyAssignmentResolver::new(ProxyRoutingPolicy::StrictProxyRequired);
        let acc = Uuid::new_v4();

        let err = resolver
            .resolve_for_account(Some(acc))
            .err()
            .ok_or("expected strict proxy error")?;
        assert_eq!(err.code(), ErrorCode::ProxyPoolExhausted);

        let mut ded = ProxyProfile::new(ProxyScheme::Socks5, "10.1.1.1", 1080);
        ded.id = "ded-1".to_owned();
        ded.health_state = ProxyHealthState::Online;
        let mut batch_px = ProxyProfile::new(ProxyScheme::Http, "10.1.1.2", 8080);
        batch_px.id = "batch-1".to_owned();
        batch_px.health_state = ProxyHealthState::Online;

        resolver.upsert_profile(ded)?;
        resolver.upsert_profile(batch_px)?;
        resolver.set_batch_override(Some("batch-1".to_owned()), None)?;

        assert_eq!(
            resolver.resolve_for_account(Some(acc))?.proxy_id(),
            Some("batch-1")
        );

        resolver.apply_assignments_batch(
            vec![ProxyAssignment {
                account_id: acc,
                mode: ProxyAssignmentMode::Dedicated,
                proxy_id: Some("ded-1".to_owned()),
                pool_id: None,
            }],
            false,
        )?;
        assert_eq!(
            resolver.resolve_for_account(Some(acc))?.proxy_id(),
            Some("ded-1")
        );
        Ok(())
    }
}
