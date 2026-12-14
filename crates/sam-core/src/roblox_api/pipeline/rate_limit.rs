//! HTTP 429 rate-limit backoff policy honoring `Retry-After` headers with bounded jitter.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial RateLimitBackoffPolicy with Retry-After parsing and jittered exponential backoff.

use rand::Rng;
use rand::rngs::OsRng;
use std::time::Duration;

/// Configurable retry and exponential backoff policy for HTTP 429 responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitBackoffPolicy {
    /// Maximum retry attempts after receiving HTTP 429.
    pub max_retries: usize,
    /// Base backoff delay in milliseconds when `Retry-After` is absent.
    pub base_delay_ms: u64,
    /// Upper ceiling on computed sleep duration in milliseconds.
    pub max_delay_ms: u64,
    /// Upper bound for random positive jitter in milliseconds.
    pub jitter_ms: u64,
}

impl RateLimitBackoffPolicy {
    /// Computes the delay before retry `attempt` (`0`-indexed), honoring `Retry-After` when present.
    pub fn next_delay(&self, attempt: usize, retry_after_header: Option<&str>) -> Option<Duration> {
        if attempt >= self.max_retries {
            return None;
        }

        let base = if let Some(secs) = retry_after_header
            .and_then(|raw| raw.trim().parse::<u64>().ok())
        {
            secs.saturating_mul(1_000)
        } else {
            let shift = (attempt as u32).min(10);
            self.base_delay_ms.saturating_mul(1u64 << shift)
        };

        let jitter = if self.jitter_ms > 0 {
            OsRng.gen_range(0..=self.jitter_ms)
        } else {
            0
        };

        let bounded = base.saturating_add(jitter).min(self.max_delay_ms);
        Some(Duration::from_millis(bounded))
    }
}

impl Default for RateLimitBackoffPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay_ms: 500,
            max_delay_ms: 15_000,
            jitter_ms: 250,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honors_retry_after_and_respects_max_retries_ceiling() {
        let policy = RateLimitBackoffPolicy {
            max_retries: 2,
            base_delay_ms: 200,
            max_delay_ms: 5_000,
            jitter_ms: 0,
        };

        assert_eq!(policy.next_delay(0, Some("3")), Some(Duration::from_millis(3_000)));
        assert_eq!(policy.next_delay(0, None), Some(Duration::from_millis(200)));
        assert_eq!(policy.next_delay(1, None), Some(Duration::from_millis(400)));
        assert_eq!(policy.next_delay(2, None), None);
    }
}
