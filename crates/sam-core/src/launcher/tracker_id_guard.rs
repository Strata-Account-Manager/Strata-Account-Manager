//! Validates and deduplicates persistent 12-digit numeric Roblox `BrowserTrackerID` values.
//!
//! Ensures every account holds a distinct 12-digit ASCII numeric tracker ID (first digit `1..=9`)
//! so multi-instance client launches never collide or accidentally close a sibling session.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial TrackerIdGuard with strict 12-digit validation and vault-wide deduplication.

use crate::account::{AccountRecord, generate_browser_tracker_id};
use std::collections::HashSet;
use uuid::Uuid;

/// Validates and repairs persistent 12-digit `browser_tracker_id` values across account sets.
pub struct TrackerIdGuard;

impl TrackerIdGuard {
    /// Returns `true` when `raw` is a canonical 12-digit ASCII numeric ID starting with `1..=9`.
    pub fn is_valid_canonical(raw: &str) -> bool {
        let trimmed = raw.trim();
        let bytes = trimmed.as_bytes();
        bytes.len() == 12
            && (b'1'..=b'9').contains(&bytes[0])
            && bytes.iter().all(u8::is_ascii_digit)
    }

    /// Returns `true` when `raw` is safe to match against running client processes (`>= 8` digits).
    pub fn is_safe_for_process_matching(raw: &str) -> bool {
        let trimmed = raw.trim();
        trimmed.len() >= 8 && trimmed.bytes().all(|b| b.is_ascii_digit())
    }

    /// Repairs any blank, malformed, or duplicate `browser_tracker_id` entries in `records`.
    ///
    /// Returns the `account_id` list of every modified record so callers can persist them atomically.
    pub fn ensure_unique_tracker_ids(records: &mut [AccountRecord]) -> Vec<Uuid> {
        let mut seen: HashSet<String> = HashSet::with_capacity(records.len());
        let mut repaired: Vec<Uuid> = Vec::new();

        for rec in records.iter_mut() {
            let trimmed = rec.browser_tracker_id.trim();
            let usable = Self::is_valid_canonical(trimmed) && !seen.contains(trimmed);
            if usable {
                if rec.browser_tracker_id != trimmed {
                    rec.browser_tracker_id = trimmed.to_owned();
                    repaired.push(rec.account_id);
                }
                seen.insert(rec.browser_tracker_id.clone());
                continue;
            }

            let mut candidate = generate_browser_tracker_id();
            while seen.contains(&candidate) {
                candidate = generate_browser_tracker_id();
            }
            rec.browser_tracker_id = candidate.clone();
            seen.insert(candidate);
            repaired.push(rec.account_id);
        }

        repaired
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;

    #[test]
    fn validates_and_deduplicates_tracker_ids_across_accounts() {
        assert!(TrackerIdGuard::is_valid_canonical("123456789012"));
        assert!(!TrackerIdGuard::is_valid_canonical("012345678901"));
        assert!(!TrackerIdGuard::is_valid_canonical("12345"));
        assert!(!TrackerIdGuard::is_valid_canonical("12345678901a"));
        assert!(TrackerIdGuard::is_safe_for_process_matching("12345678"));
        assert!(!TrackerIdGuard::is_safe_for_process_matching("1234567"));

        let mut a1 = AccountRecord::new("alpha", AccountLoginSource::Cookie);
        let mut a2 = AccountRecord::new("beta", AccountLoginSource::Cookie);
        let mut a3 = AccountRecord::new("gamma", AccountLoginSource::Cookie);
        a1.browser_tracker_id = "987654321012".to_owned();
        a2.browser_tracker_id = "987654321012".to_owned();
        a3.browser_tracker_id = "short".to_owned();

        let mut list = vec![a1, a2, a3];
        let changed = TrackerIdGuard::ensure_unique_tracker_ids(&mut list);
        assert_eq!(changed.len(), 2);
        assert_eq!(list[0].browser_tracker_id, "987654321012");
        assert!(TrackerIdGuard::is_valid_canonical(&list[1].browser_tracker_id));
        assert!(TrackerIdGuard::is_valid_canonical(&list[2].browser_tracker_id));
        assert_ne!(list[0].browser_tracker_id, list[1].browser_tracker_id);
        assert_ne!(list[1].browser_tracker_id, list[2].browser_tracker_id);
        assert_ne!(list[0].browser_tracker_id, list[2].browser_tracker_id);
    }
}
