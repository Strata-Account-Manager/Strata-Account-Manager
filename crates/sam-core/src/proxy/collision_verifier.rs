//! Intra-batch and existing dedicated proxy / exit-IP collision verifier.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial DedicatedCollisionVerifier checking proxy_id and exit_ip across existing and pending assignments.

use crate::error::{SamError, SamResult};
use crate::proxy::{ProxyAssignment, ProxyAssignmentMode, ProxyProfile};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Conflict details produced when two accounts claim the same dedicated proxy or exit IP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DedicatedCollision {
    /// Account attempting to claim the dedicated proxy.
    pub account_id: Uuid,
    /// Proxy ID involved in the collision.
    pub proxy_id: String,
    /// Conflicting account UUID already holding the same proxy or exit IP.
    pub conflicting_account_id: Uuid,
    /// Human-readable English explanation of the collision.
    pub reason: String,
}

/// Validates dedicated proxy assignments across both existing state and in-flight batches.
pub struct DedicatedCollisionVerifier;

impl DedicatedCollisionVerifier {
    /// Checks `pending` assignments against `existing` (excluding overwritten accounts) and
    /// against earlier items inside `pending` itself.
    ///
    /// Rejects collisions with [`crate::error::ErrorCode::ProxyCollision`] unless
    /// `allow_collision_override` is explicitly `true`.
    pub fn verify_batch(
        existing: &[ProxyAssignment],
        pending: &[ProxyAssignment],
        profiles: &HashMap<String, ProxyProfile>,
        allow_collision_override: bool,
    ) -> SamResult<Vec<DedicatedCollision>> {
        let pending_accounts: HashSet<Uuid> = pending.iter().map(|a| a.account_id).collect();
        let mut claimed_by_proxy: HashMap<String, Uuid> = HashMap::new();
        let mut claimed_by_exit_ip: HashMap<String, Uuid> = HashMap::new();

        // Seed maps from existing dedicated assignments that are NOT being replaced in this batch.
        for item in existing {
            if pending_accounts.contains(&item.account_id) {
                continue;
            }
            if item.mode == ProxyAssignmentMode::Dedicated
                && let Some(proxy_id) = &item.proxy_id
            {
                claimed_by_proxy.insert(proxy_id.clone(), item.account_id);
                if let Some(ip) = normalized_exit_ip(profiles, proxy_id) {
                    claimed_by_exit_ip.insert(ip, item.account_id);
                }
            }
        }

        let mut collisions = Vec::new();
        for item in pending {
            if item.mode != ProxyAssignmentMode::Dedicated {
                continue;
            }
            let Some(proxy_id) = &item.proxy_id else {
                return Err(SamError::invalid_input(format!(
                    "Dedicated proxy assignment for account {} is missing proxy_id",
                    item.account_id
                )));
            };

            if let Some(&owner) = claimed_by_proxy.get(proxy_id)
                && owner != item.account_id
            {
                collisions.push(DedicatedCollision {
                    account_id: item.account_id,
                    proxy_id: proxy_id.clone(),
                    conflicting_account_id: owner,
                    reason: format!(
                        "Dedicated proxy '{proxy_id}' is already assigned to account {owner}"
                    ),
                });
            }

            if let Some(exit_ip) = normalized_exit_ip(profiles, proxy_id)
                && let Some(&owner) = claimed_by_exit_ip.get(&exit_ip)
                && owner != item.account_id
            {
                collisions.push(DedicatedCollision {
                    account_id: item.account_id,
                    proxy_id: proxy_id.clone(),
                    conflicting_account_id: owner,
                    reason: format!(
                        "Dedicated proxy '{proxy_id}' shares exit IP '{exit_ip}' already assigned to account {owner}"
                    ),
                });
            }

            claimed_by_proxy
                .entry(proxy_id.clone())
                .or_insert(item.account_id);
            if let Some(exit_ip) = normalized_exit_ip(profiles, proxy_id) {
                claimed_by_exit_ip.entry(exit_ip).or_insert(item.account_id);
            }
        }

        if !collisions.is_empty() && !allow_collision_override {
            let summary = collisions
                .iter()
                .map(|c| c.reason.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            return Err(SamError::proxy_collision(format!(
                "Detected {} dedicated proxy collision(s): {summary}",
                collisions.len()
            )));
        }

        Ok(collisions)
    }
}

fn normalized_exit_ip(
    profiles: &HashMap<String, ProxyProfile>,
    proxy_id: &str,
) -> Option<String> {
    profiles
        .get(proxy_id)
        .and_then(|p| p.exit_ip.as_deref())
        .map(str::trim)
        .filter(|ip| !ip.is_empty() && !ip.eq_ignore_ascii_case("unknown"))
        .map(str::to_ascii_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::proxy::ProxyScheme;

    #[test]
    fn blocks_intra_batch_dedicated_proxy_and_exit_ip_collisions_by_default()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut p1 = ProxyProfile::new(ProxyScheme::Socks5, "10.0.0.1", 1080);
        p1.id = "px-a".to_owned();
        p1.exit_ip = Some("203.0.113.10".to_owned());

        let mut p2 = ProxyProfile::new(ProxyScheme::Socks5, "10.0.0.2", 1080);
        p2.id = "px-b".to_owned();
        p2.exit_ip = Some("203.0.113.10".to_owned());

        let mut profiles = HashMap::new();
        profiles.insert(p1.id.clone(), p1);
        profiles.insert(p2.id.clone(), p2);

        // 5 accounts assigned the same dedicated proxy in a single batch must be rejected.
        let same_proxy_batch: Vec<ProxyAssignment> = (0..5)
            .map(|_| ProxyAssignment {
                account_id: Uuid::new_v4(),
                mode: ProxyAssignmentMode::Dedicated,
                proxy_id: Some("px-a".to_owned()),
                pool_id: None,
            })
            .collect();

        let err = DedicatedCollisionVerifier::verify_batch(&[], &same_proxy_batch, &profiles, false)
            .err()
            .ok_or("expected collision error")?;
        assert_eq!(err.code(), ErrorCode::ProxyCollision);

        // Distinct proxy IDs sharing the exact same exit IP must also be flagged.
        let same_ip_batch = vec![
            ProxyAssignment {
                account_id: Uuid::new_v4(),
                mode: ProxyAssignmentMode::Dedicated,
                proxy_id: Some("px-a".to_owned()),
                pool_id: None,
            },
            ProxyAssignment {
                account_id: Uuid::new_v4(),
                mode: ProxyAssignmentMode::Dedicated,
                proxy_id: Some("px-b".to_owned()),
                pool_id: None,
            },
        ];
        assert!(DedicatedCollisionVerifier::verify_batch(&[], &same_ip_batch, &profiles, false).is_err());

        // Explicit override returns the collision list without failing.
        let warnings =
            DedicatedCollisionVerifier::verify_batch(&[], &same_ip_batch, &profiles, true)?;
        assert_eq!(warnings.len(), 1);
        Ok(())
    }
}
