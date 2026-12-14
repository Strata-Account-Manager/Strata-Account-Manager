//! Coordinates multi-account client launches with sequential delay or bounded async parallelism.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial BatchLaunchCoordinator with delay mode, parallel mode, and cancellation support.

use crate::launcher::runtime_contract::{
    LaunchRequest, LaunchedSessionHandle, PlatformClientRuntime,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Scheduling mode for multi-account batch launches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "strategy", rename_all = "snake_case")]
pub enum BatchLaunchStrategy {
    /// Launches accounts one-by-one with a fixed delay between invocations.
    SequentialDelay {
        /// Milliseconds to wait between consecutive launches.
        delay_ms: u64,
    },
    /// Launches accounts concurrently up to `max_concurrency`.
    AsyncParallel {
        /// Maximum simultaneous launch invocations.
        max_concurrency: usize,
    },
}

/// Outcome of a single account launch inside a batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchLaunchItemOutcome {
    /// Target account identifier.
    pub account_id: Uuid,
    /// Username associated with the launch.
    pub username: String,
    /// Spawned session handle on success.
    pub handle: Option<LaunchedSessionHandle>,
    /// Redacted English failure reason on error.
    pub error: Option<String>,
}

/// Aggregate result of a multi-account launch run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchLaunchSummary {
    /// Total accounts requested.
    pub total: usize,
    /// Number of successful launches.
    pub succeeded: usize,
    /// Number of failed launches.
    pub failed: usize,
    /// True if execution stopped early due to cancellation.
    pub cancelled: bool,
    /// Per-account launch results.
    pub items: Vec<BatchLaunchItemOutcome>,
}

/// Executes multi-account client launches safely across any `PlatformClientRuntime`.
pub struct BatchLaunchCoordinator;

impl BatchLaunchCoordinator {
    /// Runs `requests` against `runtime` according to `strategy`, emitting optional progress updates.
    pub async fn run<R>(
        runtime: Arc<R>,
        requests: Vec<LaunchRequest>,
        strategy: BatchLaunchStrategy,
        cancel: CancellationToken,
        progress_tx: Option<mpsc::Sender<BatchLaunchItemOutcome>>,
    ) -> BatchLaunchSummary
    where
        R: PlatformClientRuntime + 'static,
    {
        let total = requests.len();
        let mut items = Vec::with_capacity(total);

        match strategy {
            BatchLaunchStrategy::SequentialDelay { delay_ms } => {
                for (index, req) in requests.into_iter().enumerate() {
                    if cancel.is_cancelled() {
                        break;
                    }
                    let outcome = launch_one(runtime.as_ref(), &req).await;
                    if let Some(tx) = &progress_tx {
                        let _ = tx.send(outcome.clone()).await;
                    }
                    items.push(outcome);
                    if index + 1 < total && delay_ms > 0 {
                        tokio::select! {
                            () = cancel.cancelled() => break,
                            () = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                        }
                    }
                }
            }
            BatchLaunchStrategy::AsyncParallel { max_concurrency } => {
                let permits = Arc::new(Semaphore::new(max_concurrency.max(1)));
                let mut set = JoinSet::new();

                for req in requests {
                    if cancel.is_cancelled() {
                        break;
                    }
                    let rt = Arc::clone(&runtime);
                    let sem = Arc::clone(&permits);
                    let token = cancel.clone();
                    let tx = progress_tx.clone();
                    set.spawn(async move {
                        let _permit = match sem.acquire_owned().await {
                            Ok(p) => p,
                            Err(_) => {
                                return BatchLaunchItemOutcome {
                                    account_id: req.account_id,
                                    username: req.username,
                                    handle: None,
                                    error: Some("Batch launch semaphore closed".to_owned()),
                                };
                            }
                        };
                        if token.is_cancelled() {
                            return BatchLaunchItemOutcome {
                                account_id: req.account_id,
                                username: req.username,
                                handle: None,
                                error: Some("Cancelled before launch".to_owned()),
                            };
                        }
                        let outcome = launch_one(rt.as_ref(), &req).await;
                        if let Some(sender) = tx {
                            let _ = sender.send(outcome.clone()).await;
                        }
                        outcome
                    });
                }

                while let Some(joined) = set.join_next().await {
                    if let Ok(item) = joined {
                        items.push(item);
                    }
                }
            }
        }

        let succeeded = items.iter().filter(|i| i.handle.is_some()).count();
        let failed = items.iter().filter(|i| i.handle.is_none()).count();
        BatchLaunchSummary {
            total,
            succeeded,
            failed,
            cancelled: cancel.is_cancelled(),
            items,
        }
    }
}

async fn launch_one<R: PlatformClientRuntime>(
    runtime: &R,
    req: &LaunchRequest,
) -> BatchLaunchItemOutcome {
    match runtime.launch_session(req).await {
        Ok(handle) => BatchLaunchItemOutcome {
            account_id: req.account_id,
            username: req.username.clone(),
            handle: Some(handle),
            error: None,
        },
        Err(err) => BatchLaunchItemOutcome {
            account_id: req.account_id,
            username: req.username.clone(),
            handle: None,
            error: Some(err.message().to_owned()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::SamResult;
    use crate::launcher::runtime_contract::{
        ClientChannelInfo, LaunchTarget, MultiInstanceStatus, RunningSessionInfo, WindowRect,
    };
    use crate::security::SecretString;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct FakeRuntime(AtomicU32);

    impl PlatformClientRuntime for FakeRuntime {
        fn platform_id(&self) -> &'static str {
            "fake"
        }
        fn set_multi_instance(&self, enabled: bool) -> SamResult<MultiInstanceStatus> {
            Ok(MultiInstanceStatus {
                supported: true,
                enabled,
                singleton_guard_active: enabled,
                closed_remote_handles: 0,
            })
        }
        fn multi_instance_status(&self) -> MultiInstanceStatus {
            MultiInstanceStatus {
                supported: true,
                enabled: false,
                singleton_guard_active: false,
                closed_remote_handles: 0,
            }
        }
        fn set_cookies_773_lock(&self, enabled: bool) -> SamResult<bool> {
            Ok(enabled)
        }
        fn discover_client_channels(&self) -> Vec<ClientChannelInfo> {
            Vec::new()
        }
        async fn launch_session(&self, request: &LaunchRequest) -> SamResult<LaunchedSessionHandle> {
            let pid = self.0.fetch_add(1, Ordering::SeqCst) + 1000;
            Ok(LaunchedSessionHandle {
                pid,
                account_id: request.account_id,
                browser_tracker_id: request.browser_tracker_id.clone(),
                channel_label: "fake".to_owned(),
                redacted_uri_preview: "roblox-player:1+gameinfo:[REDACTED]".to_owned(),
            })
        }
        fn list_running_sessions(&self) -> SamResult<Vec<RunningSessionInfo>> {
            Ok(Vec::new())
        }
        fn arrange_windows(&self, _monitors: &[WindowRect]) -> SamResult<usize> {
            Ok(0)
        }
        fn protect_secret(&self, plaintext: &[u8]) -> SamResult<Vec<u8>> {
            Ok(plaintext.to_vec())
        }
        fn unprotect_secret(&self, ciphertext: &[u8]) -> SamResult<Vec<u8>> {
            Ok(ciphertext.to_vec())
        }
    }

    #[tokio::test]
    async fn launches_batch_sequentially_and_in_parallel() {
        let rt = Arc::new(FakeRuntime(AtomicU32::new(0)));
        let make_req = |name: &str| LaunchRequest {
            account_id: Uuid::new_v4(),
            username: name.to_owned(),
            alias: None,
            auth_ticket: SecretString::new("TKT"),
            browser_tracker_id: "111222333444".to_owned(),
            target: LaunchTarget::Place {
                place_id: 1818,
                is_teleport: false,
            },
            channel: None,
            preferred_executable: None,
            locale: "en_us".to_owned(),
        };

        let seq = BatchLaunchCoordinator::run(
            Arc::clone(&rt),
            vec![make_req("a1"), make_req("a2")],
            BatchLaunchStrategy::SequentialDelay { delay_ms: 5 },
            CancellationToken::new(),
            None,
        )
        .await;
        assert_eq!(seq.succeeded, 2);
        assert_eq!(seq.failed, 0);

        let par = BatchLaunchCoordinator::run(
            rt,
            vec![make_req("b1"), make_req("b2"), make_req("b3")],
            BatchLaunchStrategy::AsyncParallel { max_concurrency: 2 },
            CancellationToken::new(),
            None,
        )
        .await;
        assert_eq!(par.succeeded, 3);
        assert!(!par.cancelled);
    }
}
