//! Deterministic vault merge engine for Two-Way and One-Way multi-device synchronization.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial VaultSyncMerger implementing TwoWay LWW merge, OneWayLocalToPeer, OneWayPeerToLocal, Paused, and tombstone handling.

use crate::account::AccountRecord;
use crate::remote::device_sync_models::SyncMode;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Summary metrics produced by a vault merge operation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncMergeStats {
    /// Accounts newly added to the local vault from the peer.
    pub added_locally: usize,
    /// Existing local accounts updated with newer peer data.
    pub updated_locally: usize,
    /// Local accounts removed because of a newer peer deletion tombstone.
    pub deleted_locally: usize,
    /// Total accounts sent to the peer in this round.
    pub pushed_to_peer: usize,
}

/// Output returned by [`VaultSyncMerger::merge`].
#[derive(Debug, Clone)]
pub struct VaultSyncMergeResult {
    /// Resulting local account list to persist (only changed when `local_modified == true`).
    pub merged_accounts: Vec<AccountRecord>,
    /// Merged tombstone set `(account_id, deleted_at_utc)`.
    pub merged_tombstones: Vec<(Uuid, DateTime<Utc>)>,
    /// True if the local vault should be updated with `merged_accounts`.
    pub local_modified: bool,
    /// Merge statistics for audit logging and UI feedback.
    pub stats: SyncMergeStats,
}

/// Pure, deterministic CRDT-style vault merger supporting 2-way and directional 1-way sync.
pub struct VaultSyncMerger;

impl VaultSyncMerger {
    /// Merges `remote_accounts` + `remote_tombstones` into `local_accounts` + `local_tombstones`
    /// strictly honoring the configured [`SyncMode`].
    pub fn merge(
        local_accounts: &[AccountRecord],
        local_tombstones: &[(Uuid, DateTime<Utc>)],
        remote_accounts: &[AccountRecord],
        remote_tombstones: &[(Uuid, DateTime<Utc>)],
        mode: SyncMode,
    ) -> VaultSyncMergeResult {
        match mode {
            SyncMode::Paused | SyncMode::OneWayLocalToPeer => VaultSyncMergeResult {
                merged_accounts: local_accounts.to_vec(),
                merged_tombstones: local_tombstones.to_vec(),
                local_modified: false,
                stats: SyncMergeStats {
                    pushed_to_peer: if mode == SyncMode::OneWayLocalToPeer {
                        local_accounts.len()
                    } else {
                        0
                    },
                    ..SyncMergeStats::default()
                },
            },
            SyncMode::TwoWay | SyncMode::OneWayPeerToLocal => {
                merge_incoming(
                    local_accounts,
                    local_tombstones,
                    remote_accounts,
                    remote_tombstones,
                    mode == SyncMode::TwoWay,
                )
            }
        }
    }
}

fn merge_incoming(
    local_accounts: &[AccountRecord],
    local_tombstones: &[(Uuid, DateTime<Utc>)],
    remote_accounts: &[AccountRecord],
    remote_tombstones: &[(Uuid, DateTime<Utc>)],
    push_back: bool,
) -> VaultSyncMergeResult {
    let mut tomb_map: HashMap<Uuid, DateTime<Utc>> = HashMap::new();
    for &(id, ts) in local_tombstones.iter().chain(remote_tombstones.iter()) {
        tomb_map
            .entry(id)
            .and_modify(|cur| {
                if ts > *cur {
                    *cur = ts;
                }
            })
            .or_insert(ts);
    }

    let mut map: HashMap<Uuid, AccountRecord> = local_accounts
        .iter()
        .cloned()
        .map(|a| (a.account_id, a))
        .collect();

    let mut stats = SyncMergeStats::default();
    let mut local_modified = false;

    // Apply incoming remote tombstones to existing local records.
    for &(del_id, del_ts) in remote_tombstones {
        if let Some(existing) = map.get(&del_id)
            && del_ts >= record_freshness(existing)
        {
            map.remove(&del_id);
            stats.deleted_locally += 1;
            local_modified = true;
        }
    }

    // Merge incoming remote accounts by last-write-wins timestamp.
    for remote in remote_accounts {
        let remote_ts = record_freshness(remote);
        if let Some(&del_ts) = tomb_map.get(&remote.account_id)
            && del_ts >= remote_ts
        {
            continue;
        }
        match map.get(&remote.account_id) {
            None => {
                map.insert(remote.account_id, remote.clone());
                stats.added_locally += 1;
                local_modified = true;
            }
            Some(local) => {
                if remote_ts > record_freshness(local) {
                    map.insert(remote.account_id, remote.clone());
                    stats.updated_locally += 1;
                    local_modified = true;
                }
            }
        }
    }

    let mut merged_accounts: Vec<AccountRecord> = map.into_values().collect();
    merged_accounts.sort_by(|a, b| a.created_at_utc.cmp(&b.created_at_utc));
    if push_back {
        stats.pushed_to_peer = merged_accounts.len();
    }
    let merged_tombstones: Vec<(Uuid, DateTime<Utc>)> = tomb_map.into_iter().collect();

    VaultSyncMergeResult {
        merged_accounts,
        merged_tombstones,
        local_modified,
        stats,
    }
}

/// Computes the most recent modification/activity timestamp of an `AccountRecord`.
pub fn record_freshness(rec: &AccountRecord) -> DateTime<Utc> {
    rec.last_checked_utc
        .into_iter()
        .chain(rec.last_used_utc)
        .chain(rec.last_refresh_attempt_utc)
        .chain(std::iter::once(rec.created_at_utc))
        .max()
        .unwrap_or(rec.created_at_utc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use chrono::Duration;

    #[test]
    fn enforces_two_way_and_one_way_directional_merge_and_tombstones() {
        let now = Utc::now();
        let mut local_a = AccountRecord::new("local_only", AccountLoginSource::Cookie);
        local_a.created_at_utc = now - Duration::minutes(10);

        let mut shared_old = AccountRecord::new("shared_acc", AccountLoginSource::UserPass);
        shared_old.created_at_utc = now - Duration::minutes(10);
        shared_old.robux_balance = Some(100);

        let mut shared_new = shared_old.clone();
        shared_new.robux_balance = Some(999);
        shared_new.last_checked_utc = Some(now);

        let mut remote_b = AccountRecord::new("remote_only", AccountLoginSource::QuickLogin);
        remote_b.created_at_utc = now - Duration::minutes(5);

        // 1. OneWayLocalToPeer MUST NOT alter local vault.
        let push_only = VaultSyncMerger::merge(
            &[local_a.clone(), shared_old.clone()],
            &[],
            &[shared_new.clone(), remote_b.clone()],
            &[],
            SyncMode::OneWayLocalToPeer,
        );
        assert!(!push_only.local_modified);
        assert_eq!(push_only.merged_accounts.len(), 2);
        assert_eq!(push_only.stats.pushed_to_peer, 2);

        // 2. TwoWay merges newer shared_new, adds remote_b, and respects tombstone on local_a.
        let two_way = VaultSyncMerger::merge(
            &[local_a.clone(), shared_old.clone()],
            &[],
            &[shared_new.clone(), remote_b.clone()],
            &[(local_a.account_id, now)],
            SyncMode::TwoWay,
        );
        assert!(two_way.local_modified);
        assert_eq!(two_way.stats.added_locally, 1);
        assert_eq!(two_way.stats.updated_locally, 1);
        assert_eq!(two_way.stats.deleted_locally, 1);
        assert_eq!(two_way.merged_accounts.len(), 2);
        let shared_res = two_way
            .merged_accounts
            .iter()
            .find(|a| a.account_id == shared_old.account_id);
        assert_eq!(shared_res.and_then(|a| a.robux_balance), Some(999));

        // 3. OneWayPeerToLocal pulls changes without pushing back.
        let pull_only = VaultSyncMerger::merge(
            &[shared_old],
            &[],
            &[remote_b],
            &[],
            SyncMode::OneWayPeerToLocal,
        );
        assert!(pull_only.local_modified);
        assert_eq!(pull_only.stats.pushed_to_peer, 0);
        assert_eq!(pull_only.merged_accounts.len(), 2);
    }
}
