//! `BackgroundMaintenanceScheduler`: cookie health checks, >20-day refresh, and ban cleanup.
//!
//! Supports clean cooperative shutdown in `< 50ms` via [`CancellationToken`].
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial BackgroundMaintenanceScheduler with ban cleanup, aging refresh filter, and instant cancellation.

use crate::account::{AccountHealthStatus, AccountRecord, CookieAgingStage};
use crate::error::SamResult;
use crate::storage::VaultRepository;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Policy selecting which moderated accounts [`BanCleanupService`] removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BanCleanupPolicy {
    /// Remove only permanently terminated accounts.
    PermanentOnly,
    /// Remove both permanently terminated and temporarily suspended accounts.
    PermanentAndTemporary,
}

/// Event emitted to the UI whenever a background maintenance cycle completes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaintenanceEvent {
    /// Number of accounts due for >20-day cookie aging refresh (excluding `no_cookie_refresh`).
    pub aging_refresh_candidates: usize,
    /// Number of banned accounts removed during cleanup, if enabled.
    pub bans_removed: usize,
}

/// Identifies accounts eligible for automatic cookie refresh and removes banned accounts cleanly.
pub struct BackgroundMaintenanceScheduler {
    shutdown: CancellationToken,
    broadcaster: broadcast::Sender<MaintenanceEvent>,
}

impl BackgroundMaintenanceScheduler {
    /// Creates a new scheduler backed by a cooperative [`CancellationToken`].
    pub fn new() -> Self {
        let (broadcaster, _) = broadcast::channel(64);
        Self {
            shutdown: CancellationToken::new(),
            broadcaster,
        }
    }

    /// Subscribes to [`MaintenanceEvent`] updates for reactive UI refresh.
    pub fn subscribe(&self) -> broadcast::Receiver<MaintenanceEvent> {
        self.broadcaster.subscribe()
    }

    /// Returns a clone of the cooperative shutdown token.
    pub fn shutdown_token(&self) -> CancellationToken {
        self.shutdown.clone()
    }

    /// Triggers immediate cooperative shutdown of all spawned maintenance tasks.
    pub fn shutdown(&self) {
        self.shutdown.cancel();
    }

    /// Returns accounts whose cookies exceeded `warn_days` and do NOT opt out via `no_cookie_refresh`.
    pub fn select_aging_refresh_candidates(
        accounts: &[AccountRecord],
        warn_days: u64,
        critical_days: u64,
    ) -> Vec<Uuid> {
        let now = Utc::now();
        accounts
            .iter()
            .filter(|acc| !acc.no_cookie_refresh && acc.security_token.is_some())
            .filter(|acc| {
                matches!(
                    acc.cookie_aging_stage(now, warn_days, critical_days),
                    CookieAgingStage::Warning { .. } | CookieAgingStage::Critical { .. }
                )
            })
            .map(|acc| acc.account_id)
            .collect()
    }

    /// Removes banned accounts matching `policy` from `vault` atomically and returns removed UUIDs.
    pub async fn cleanup_banned_accounts<V: VaultRepository>(
        vault: &V,
        policy: BanCleanupPolicy,
    ) -> SamResult<Vec<Uuid>> {
        let accounts = vault.list().await?;
        let mut removed = Vec::new();
        for acc in accounts {
            let should_remove = match policy {
                BanCleanupPolicy::PermanentOnly => {
                    acc.status == AccountHealthStatus::BannedPermanent
                }
                BanCleanupPolicy::PermanentAndTemporary => matches!(
                    acc.status,
                    AccountHealthStatus::BannedPermanent | AccountHealthStatus::BannedTemporary
                ),
            };
            if should_remove && vault.delete_atomic(acc.account_id).await? {
                removed.push(acc.account_id);
            }
        }
        Ok(removed)
    }

    /// Spawns a periodic background maintenance ticker that exits immediately on `shutdown()`.
    pub fn spawn_periodic_scan<V: VaultRepository + 'static>(
        &self,
        vault: std::sync::Arc<V>,
        interval: Duration,
        warn_days: u64,
        critical_days: u64,
        auto_cleanup: Option<BanCleanupPolicy>,
    ) -> JoinHandle<()> {
        let token = self.shutdown.clone();
        let tx = self.broadcaster.clone();
        let safe_interval = interval.max(Duration::from_millis(50));

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(safe_interval);
            loop {
                tokio::select! {
                    _ = token.cancelled() => break,
                    _ = ticker.tick() => {
                        let bans_removed = if let Some(policy) = auto_cleanup {
                            Self::cleanup_banned_accounts(vault.as_ref(), policy)
                                .await
                                .map(|ids| ids.len())
                                .unwrap_or(0)
                        } else {
                            0
                        };

                        let aging_candidates = vault
                            .list()
                            .await
                            .map(|list| {
                                Self::select_aging_refresh_candidates(&list, warn_days, critical_days)
                                    .len()
                            })
                            .unwrap_or(0);

                        let _ = tx.send(MaintenanceEvent {
                            aging_refresh_candidates: aging_candidates,
                            bans_removed,
                        });
                    }
                }
            }
        })
    }
}

impl Default for BackgroundMaintenanceScheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::security::{SecretString, VaultUnlockKey};
    use crate::storage::AtomicVaultStore;
    use chrono::Duration as ChronoDuration;
    use std::sync::Arc;
    use std::time::Instant;
    use tempfile::tempdir;
    use zeroize::Zeroizing;

    #[tokio::test]
    async fn respects_no_cookie_refresh_cleans_bans_and_stops_within_50ms()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let store = Arc::new(AtomicVaultStore::open_or_create(
            dir.path().join("vault.samv"),
            VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x99u8; 32])),
            true,
            6,
        )?);

        let mut old_refreshable = AccountRecord::new("old_acc", AccountLoginSource::Cookie);
        old_refreshable.security_token = Some(SecretString::new("ck-old"));
        old_refreshable.last_used_utc = Some(Utc::now() - ChronoDuration::days(30));

        let mut old_opt_out = AccountRecord::new("optout_acc", AccountLoginSource::Cookie);
        old_opt_out.security_token = Some(SecretString::new("ck-optout"));
        old_opt_out.last_used_utc = Some(Utc::now() - ChronoDuration::days(35));
        old_opt_out.no_cookie_refresh = true;

        let mut perm_banned = AccountRecord::new("banned_acc", AccountLoginSource::Cookie);
        perm_banned.status = AccountHealthStatus::BannedPermanent;

        store.upsert_atomic(old_refreshable.clone()).await?;
        store.upsert_atomic(old_opt_out).await?;
        store.upsert_atomic(perm_banned).await?;

        let candidates = BackgroundMaintenanceScheduler::select_aging_refresh_candidates(
            &store.list().await?,
            20,
            60,
        );
        assert_eq!(candidates, vec![old_refreshable.account_id]);

        let removed = BackgroundMaintenanceScheduler::cleanup_banned_accounts(
            store.as_ref(),
            BanCleanupPolicy::PermanentOnly,
        )
        .await?;
        assert_eq!(removed.len(), 1);
        assert_eq!(store.list().await?.len(), 2);

        let scheduler = BackgroundMaintenanceScheduler::new();
        let handle = scheduler.spawn_periodic_scan(
            Arc::clone(&store),
            Duration::from_secs(60),
            20,
            60,
            None,
        );
        let started = Instant::now();
        scheduler.shutdown();
        handle.await?;
        assert!(started.elapsed() < Duration::from_millis(50));
        Ok(())
    }
}
