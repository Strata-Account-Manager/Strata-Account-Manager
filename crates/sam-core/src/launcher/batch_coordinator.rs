//! Coordinates multi-account client launches with sequential delay or bounded async parallelism.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Annotate explicit `BatchLaunchProgressEvent` channel type in unit test for strict type inference.
//! - 1.0.1 (2026-12-16): Add `run_sequential_with_factory` invoking `prepare_before_launch`, lazy AuthTicket generation per account, live progress events, and instant cancellation.
//! - 1.0.0 (2026-12-13): Initial BatchLaunchCoordinator with delay mode, parallel mode, and cancellation support.

use crate::error::SamResult;
use crate::launcher::runtime_contract::{
    LaunchRequest, LaunchedSessionHandle, PlatformClientRuntime,
};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Lifecycle phase emitted for live UI batch launch progress tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchLaunchStage {
    /// Preparing OS singleton state, requesting a fresh AuthTicket, and spawning client.
    Launching,
    /// Client launch succeeded for this account.
    Launched,
    /// Client launch failed for this account (batch continues to remaining accounts).
    Failed,
    /// Waiting `delay_ms` before starting the next account in the queue.
    Waiting,
    /// Batch stopped early at the user's request.
    Cancelled,
}

/// Real-time progress notification emitted during sequential batch game launches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchLaunchProgressEvent {
    /// 1-based index of the current account (`1..=total`).
    pub index: usize,
    /// Total accounts queued in this batch.
    pub total: usize,
    /// Target account identifier.
    pub account_id: Uuid,
    /// Target Roblox username.
    pub username: String,
    /// Current lifecycle stage for this account.
    pub stage: BatchLaunchStage,
    /// Spawned OS process ID when available (`0` for indirect protocol handlers).
    pub pid: u32,
    /// Active launch handler label when available.
    pub channel_label: Option<String>,
    /// Redacted failure reason when `stage == BatchLaunchStage::Failed`.
    pub error: Option<String>,
    /// Configured inter-launch delay in milliseconds when `stage == BatchLaunchStage::Waiting`.
    pub delay_ms: u64,
}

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

    /// Launches queued items sequentially with a fresh per-item `LaunchRequest` produced right
    /// before each spawn (preventing stale AuthTickets), invoking `prepare_before_launch()`,
    /// emitting live [`BatchLaunchProgressEvent`] updates, and sleeping `delay_ms` cancellably.
    pub async fn run_sequential_with_factory<R, T, F, Fut>(
        runtime: Arc<R>,
        entries: Vec<(Uuid, String, T)>,
        delay_ms: u64,
        cancel: CancellationToken,
        progress_tx: Option<mpsc::Sender<BatchLaunchProgressEvent>>,
        mut build_request: F,
    ) -> BatchLaunchSummary
    where
        R: PlatformClientRuntime + 'static,
        F: FnMut(T) -> Fut,
        Fut: Future<Output = SamResult<LaunchRequest>>,
    {
        let total = entries.len();
        let mut items = Vec::with_capacity(total);

        for (idx, (account_id, username, payload)) in entries.into_iter().enumerate() {
            let one_based = idx + 1;
            if cancel.is_cancelled() {
                emit_progress(&progress_tx, BatchLaunchProgressEvent {
                    index: one_based, total, account_id, username, stage: BatchLaunchStage::Cancelled,
                    pid: 0, channel_label: None, error: None, delay_ms: 0,
                }).await;
                break;
            }
            emit_progress(&progress_tx, BatchLaunchProgressEvent {
                index: one_based, total, account_id, username: username.clone(), stage: BatchLaunchStage::Launching,
                pid: 0, channel_label: None, error: None, delay_ms: 0,
            }).await;
            let _ = runtime.prepare_before_launch();
            let outcome = match build_request(payload).await {
                Ok(req) => launch_one(runtime.as_ref(), &req).await,
                Err(err) => BatchLaunchItemOutcome { account_id, username: username.clone(), handle: None, error: Some(err.message().to_owned()) },
            };
            let (stage, pid, channel_label, error) = match &outcome.handle {
                Some(h) => (BatchLaunchStage::Launched, h.pid, Some(h.channel_label.clone()), None),
                None => (BatchLaunchStage::Failed, 0, None, outcome.error.clone()),
            };
            emit_progress(&progress_tx, BatchLaunchProgressEvent {
                index: one_based, total, account_id, username: username.clone(), stage, pid, channel_label, error, delay_ms: 0,
            }).await;
            items.push(outcome);
            if one_based < total && delay_ms > 0 {
                emit_progress(&progress_tx, BatchLaunchProgressEvent {
                    index: one_based, total, account_id, username, stage: BatchLaunchStage::Waiting,
                    pid: 0, channel_label: None, error: None, delay_ms,
                }).await;
                tokio::select! {
                    () = cancel.cancelled() => break,
                    () = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                }
            }
        }
        let succeeded = items.iter().filter(|i| i.handle.is_some()).count();
        let failed = items.iter().filter(|i| i.handle.is_none()).count();
        BatchLaunchSummary { total, succeeded, failed, cancelled: cancel.is_cancelled(), items }
    }
}

async fn emit_progress(tx: &Option<mpsc::Sender<BatchLaunchProgressEvent>>, ev: BatchLaunchProgressEvent) {
    if let Some(sender) = tx { let _ = sender.send(ev).await; }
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

    struct FakeRuntime {
        next_pid: AtomicU32,
        prep_calls: AtomicU32,
    }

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
                ..Default::default()
            })
        }
        fn multi_instance_status(&self) -> MultiInstanceStatus {
            MultiInstanceStatus {
                supported: true,
                ..Default::default()
            }
        }
        fn set_cookies_773_lock(&self, enabled: bool) -> SamResult<bool> {
            Ok(enabled)
        }
        fn prepare_before_launch(&self) -> SamResult<usize> {
            self.prep_calls.fetch_add(1, Ordering::SeqCst);
            Ok(1)
        }
        fn discover_client_channels(&self) -> Vec<ClientChannelInfo> {
            Vec::new()
        }
        async fn launch_session(&self, request: &LaunchRequest) -> SamResult<LaunchedSessionHandle> {
            let pid = self.next_pid.fetch_add(1, Ordering::SeqCst) + 1000;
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
        let rt = Arc::new(FakeRuntime {
            next_pid: AtomicU32::new(0),
            prep_calls: AtomicU32::new(0),
        });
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
            Arc::clone(&rt),
            vec![make_req("b1"), make_req("b2"), make_req("b3")],
            BatchLaunchStrategy::AsyncParallel { max_concurrency: 2 },
            CancellationToken::new(),
            None,
        )
        .await;
        assert_eq!(par.succeeded, 3);
        assert!(!par.cancelled);

        // Verify sequential lazy factory calls `prepare_before_launch` and cancels cleanly mid-delay.
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        let (tx, mut rx) = mpsc::channel::<BatchLaunchProgressEvent>(16);
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let entries = vec![(id1, "c1".to_owned(), "c1"), (id2, "c2".to_owned(), "c2")];
        let watcher = tokio::spawn(async move {
            let mut saw_waiting = false;
            while let Some(ev) = rx.recv().await {
                if ev.stage == BatchLaunchStage::Waiting {
                    saw_waiting = true;
                    cancel_clone.cancel();
                }
            }
            saw_waiting
        });
        let lazy = BatchLaunchCoordinator::run_sequential_with_factory(
            Arc::clone(&rt),
            entries,
            500,
            cancel,
            Some(tx),
            |name| async move { Ok(make_req(name)) },
        )
        .await;
        assert!(watcher.await.unwrap_or(false));
        assert!(lazy.cancelled);
        assert_eq!(lazy.succeeded, 1);
        assert_eq!(rt.prep_calls.load(Ordering::SeqCst), 1);
    }
}
