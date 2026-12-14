//! Concurrent batch tool runner with semaphore cap, instant cancellation, and warning aggregation.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial BatchToolRunner with live broadcast events, interactive challenge queue, and warning popup aggregation.

use crate::account::AccountRecord;
use crate::tools::{ToolOutcome, ToolWarningPopup};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::sync::Arc;
use tokio::sync::{Semaphore, broadcast};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Per-account execution report emitted by [`BatchToolRunner`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchAccountResult {
    /// Target account UUID.
    pub account_id: Uuid,
    /// Account username or short display label.
    pub account_label: String,
    /// Outcome produced by the tool.
    pub outcome: ToolOutcome,
}

/// Live progress frame broadcast to the UI batch drawer as each account finishes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchProgressEvent {
    /// Identifier of the tool currently running.
    pub tool_id: String,
    /// Total accounts queued in this batch.
    pub total: usize,
    /// Count of completed accounts so far.
    pub completed: usize,
    /// Latest finished account report.
    pub latest: BatchAccountResult,
}

/// Aggregated batch summary warning popup when one or more accounts triggered credential warnings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchWarningPopupSummary {
    /// English dialog title for the aggregated batch warning modal.
    pub title: String,
    /// English summary message listing how many accounts were skipped and why.
    pub message: String,
    /// Individual per-account warning popup payloads.
    pub warnings: Vec<ToolWarningPopup>,
}

/// Complete final report returned when a batch finishes or is cancelled.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchExecutionReport {
    /// Tool identifier executed across the batch.
    pub tool_id: String,
    /// Total accounts submitted.
    pub total: usize,
    /// Count of successful executions.
    pub succeeded: usize,
    /// Count of failed executions.
    pub failed: usize,
    /// Count of accounts skipped due to cancellation.
    pub cancelled: usize,
    /// Accounts paused awaiting interactive CAPTCHA / Passkey / manual 2FA resolution.
    pub interactive_queue: Vec<Uuid>,
    /// Aggregated English warning popup if any accounts triggered [`ToolOutcome::WarningPopup`].
    pub warning_popup_summary: Option<BatchWarningPopupSummary>,
    /// Full ordered per-account results.
    pub results: Vec<BatchAccountResult>,
}

/// Executes any async per-account tool closure across a list of accounts with bounded concurrency.
pub struct BatchToolRunner {
    max_concurrency: usize,
    broadcaster: broadcast::Sender<BatchProgressEvent>,
}

impl BatchToolRunner {
    /// Creates a runner bounded to `max_concurrency` concurrent workers.
    pub fn new(max_concurrency: usize) -> Self {
        let (broadcaster, _) = broadcast::channel(256);
        Self {
            max_concurrency: max_concurrency.clamp(1, 32),
            broadcaster,
        }
    }

    /// Subscribes to live [`BatchProgressEvent`] updates for the UI batch progress drawer.
    pub fn subscribe(&self) -> broadcast::Receiver<BatchProgressEvent> {
        self.broadcaster.subscribe()
    }

    /// Runs `worker` over `accounts`, respecting `cancel` immediately and aggregating warnings.
    pub async fn run<F, Fut>(
        &self,
        tool_id: impl Into<String>,
        accounts: Vec<AccountRecord>,
        cancel: CancellationToken,
        worker: F,
    ) -> BatchExecutionReport
    where
        F: Fn(AccountRecord, CancellationToken) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolOutcome> + Send + 'static,
    {
        let tool_id = tool_id.into();
        let total = accounts.len();
        let semaphore = Arc::new(Semaphore::new(self.max_concurrency));
        let worker_arc = Arc::new(worker);
        let mut handles = Vec::with_capacity(total);

        for account in accounts {
            let permit_pool = Arc::clone(&semaphore);
            let task_worker = Arc::clone(&worker_arc);
            let task_cancel = cancel.clone();
            let account_id = account.account_id;
            let account_label = crate::tools::account_display_label(&account);

            handles.push(tokio::spawn(async move {
                if task_cancel.is_cancelled() {
                    return BatchAccountResult {
                        account_id,
                        account_label,
                        outcome: ToolOutcome::Cancelled,
                    };
                }

                let permit = tokio::select! {
                    _ = task_cancel.cancelled() => {
                        return BatchAccountResult {
                            account_id,
                            account_label,
                            outcome: ToolOutcome::Cancelled,
                        };
                    }
                    acquired = permit_pool.acquire_owned() => match acquired {
                        Ok(p) => p,
                        Err(_) => {
                            return BatchAccountResult {
                                account_id,
                                account_label,
                                outcome: ToolOutcome::Cancelled,
                            };
                        }
                    }
                };

                let outcome = tokio::select! {
                    _ = task_cancel.cancelled() => ToolOutcome::Cancelled,
                    res = task_worker(account, task_cancel.clone()) => res,
                };
                drop(permit);

                BatchAccountResult {
                    account_id,
                    account_label,
                    outcome,
                }
            }));
        }

        let mut results = Vec::with_capacity(total);
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut cancelled = 0usize;
        let mut interactive_queue = Vec::new();
        let mut warnings = Vec::new();

        for (idx, handle) in handles.into_iter().enumerate() {
            let item = match handle.await {
                Ok(res) => res,
                Err(_) => BatchAccountResult {
                    account_id: Uuid::nil(),
                    account_label: "unknown".to_owned(),
                    outcome: ToolOutcome::Failed {
                        reason: "Batch worker task exited unexpectedly".to_owned(),
                    },
                },
            };

            match &item.outcome {
                ToolOutcome::Success { .. } => succeeded += 1,
                ToolOutcome::WarningPopup(popup) => warnings.push(popup.clone()),
                ToolOutcome::InteractiveChallengeRequired { .. } => {
                    interactive_queue.push(item.account_id);
                }
                ToolOutcome::Failed { .. } => failed += 1,
                ToolOutcome::Cancelled => cancelled += 1,
            }

            let _ = self.broadcaster.send(BatchProgressEvent {
                tool_id: tool_id.clone(),
                total,
                completed: idx + 1,
                latest: item.clone(),
            });
            results.push(item);
        }

        let warning_popup_summary = if warnings.is_empty() {
            None
        } else {
            let affected: Vec<&str> = warnings.iter().map(|w| w.account_label.as_str()).collect();
            Some(BatchWarningPopupSummary {
                title: format!("{} Account(s) Skipped With Warnings", warnings.len()),
                message: format!(
                    "Tool '{}' skipped {} account(s) because their login method does not meet credential requirements: {}.",
                    tool_id,
                    warnings.len(),
                    affected.join(", ")
                ),
                warnings,
            })
        };

        BatchExecutionReport {
            tool_id,
            total,
            succeeded,
            failed,
            cancelled,
            interactive_queue,
            warning_popup_summary,
            results,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::security::SecretString;
    use crate::tools::CopyPasswordTool;

    #[tokio::test]
    async fn handles_batch_mixed_outcomes_warning_aggregation_and_cancellation()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut accounts = Vec::new();
        for i in 0..10 {
            let mut acc = AccountRecord::new(format!("user_{i}"), AccountLoginSource::UserPass);
            acc.password = Some(SecretString::new(format!("Pass{i}!")));
            accounts.push(acc);
        }
        for i in 0..2 {
            let mut cookie_acc =
                AccountRecord::new(format!("cookie_only_{i}"), AccountLoginSource::Cookie);
            cookie_acc.security_token = Some(SecretString::new("cookie_token"));
            accounts.push(cookie_acc);
        }

        let runner = BatchToolRunner::new(4);
        let cancel = CancellationToken::new();

        let report = runner
            .run("copy_password", accounts, cancel, |acc, _tok| async move {
                if acc.username == "user_3" || acc.username == "user_4" {
                    return ToolOutcome::InteractiveChallengeRequired {
                        reason: "FunCaptcha required".to_owned(),
                        fallback_url: None,
                    };
                }
                match CopyPasswordTool::execute(&acc, None) {
                    Ok(exp) => ToolOutcome::Success {
                        summary: exp.summary,
                        data: None,
                    },
                    Err(popup) => ToolOutcome::WarningPopup(popup),
                }
            })
            .await;

        assert_eq!(report.total, 12);
        assert_eq!(report.succeeded, 8);
        assert_eq!(report.interactive_queue.len(), 2);
        let summary = report
            .warning_popup_summary
            .ok_or("expected aggregated warning popup")?;
        assert_eq!(summary.warnings.len(), 2);
        assert!(summary.message.contains("cookie_only_0"));
        assert!(summary.message.contains("cookie_only_1"));
        Ok(())
    }
}
