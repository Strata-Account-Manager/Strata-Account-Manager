//! Atomic proxy rotation tracker supporting request, account, and time-interval cadences.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial ProxyRotationTracker using AtomicU64 counters and monotonic intervals.

use crate::proxy::ProxyRotationPolicy;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Tracks live request, account, and elapsed-time rotation counters for proxy pools and batches.
pub struct ProxyRotationTracker {
    request_count: AtomicU64,
    account_count: AtomicU64,
    rotation_epoch: AtomicU64,
    last_rotated_at: Mutex<Instant>,
}

impl ProxyRotationTracker {
    /// Creates a new tracker initialized at epoch zero.
    pub fn new() -> Self {
        Self {
            request_count: AtomicU64::new(0),
            account_count: AtomicU64::new(0),
            rotation_epoch: AtomicU64::new(0),
            last_rotated_at: Mutex::new(Instant::now()),
        }
    }

    /// Records one completed or dispatched HTTP request and advances epoch when `policy` triggers.
    pub fn record_request(&self, policy: ProxyRotationPolicy) -> u64 {
        let count = self.request_count.fetch_add(1, Ordering::Relaxed) + 1;
        if let ProxyRotationPolicy::PerRequests(limit) = policy
            && limit > 0
            && count.is_multiple_of(limit)
        {
            return self.rotation_epoch.fetch_add(1, Ordering::Relaxed) + 1;
        }
        self.check_interval_rotation(policy)
    }

    /// Records one processed batch account and advances epoch when `policy` triggers.
    pub fn record_account(&self, policy: ProxyRotationPolicy) -> u64 {
        let count = self.account_count.fetch_add(1, Ordering::Relaxed) + 1;
        if let ProxyRotationPolicy::PerAccounts(limit) = policy
            && limit > 0
            && count.is_multiple_of(limit)
        {
            return self.rotation_epoch.fetch_add(1, Ordering::Relaxed) + 1;
        }
        self.check_interval_rotation(policy)
    }

    /// Evaluates elapsed-time rotation and returns the current monotonically increasing epoch.
    pub fn current_epoch(&self, policy: ProxyRotationPolicy) -> u64 {
        self.check_interval_rotation(policy)
    }

    /// Returns total requests recorded since tracker initialization.
    pub fn total_requests(&self) -> u64 {
        self.request_count.load(Ordering::Relaxed)
    }

    /// Returns total accounts recorded since tracker initialization.
    pub fn total_accounts(&self) -> u64 {
        self.account_count.load(Ordering::Relaxed)
    }

    fn check_interval_rotation(&self, policy: ProxyRotationPolicy) -> u64 {
        if let ProxyRotationPolicy::IntervalSeconds(secs) = policy
            && secs > 0
            && let Ok(mut guard) = self.last_rotated_at.lock()
            && guard.elapsed() >= Duration::from_secs(secs)
        {
            *guard = Instant::now();
            return self.rotation_epoch.fetch_add(1, Ordering::Relaxed) + 1;
        }
        self.rotation_epoch.load(Ordering::Relaxed)
    }
}

impl Default for ProxyRotationTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advances_rotation_epoch_on_request_and_account_thresholds() {
        let tracker = ProxyRotationTracker::new();
        let req_policy = ProxyRotationPolicy::PerRequests(3);

        assert_eq!(tracker.record_request(req_policy), 0);
        assert_eq!(tracker.record_request(req_policy), 0);
        assert_eq!(tracker.record_request(req_policy), 1);
        assert_eq!(tracker.total_requests(), 3);

        let acc_policy = ProxyRotationPolicy::PerAccounts(2);
        assert_eq!(tracker.record_account(acc_policy), 1);
        assert_eq!(tracker.record_account(acc_policy), 2);
        assert_eq!(tracker.total_accounts(), 2);
    }
}
