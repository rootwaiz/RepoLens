use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::errors::CoreError;

const DEFAULT_PROGRESS_INTERVAL: usize = 64;

/// Thread-safe cooperative cancellation flag shared with long-running core operations.
#[derive(Debug, Clone, Default)]
pub struct CancellationFlag {
    cancelled: Arc<AtomicBool>,
}

impl CancellationFlag {
    /// Creates an uncancelled flag.
    pub fn new() -> Self {
        Self::default()
    }

    /// Signals cooperative cancellation to any operation observing this flag.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Returns `true` if cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Returns `Err(CoreError::OperationCancelled)` when cancellation has been requested.
    pub fn check(&self) -> Result<(), CoreError> {
        if self.is_cancelled() {
            Err(CoreError::OperationCancelled)
        } else {
            Ok(())
        }
    }
}

/// Coarse-grained execution stage reported during repository operations.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OperationStage {
    DiscoveringReferences,
    TraversingHistory,
    BuildingGraph,
    ComputingAnalytics,
    DiffingCommits,
    ReadingCache,
    WritingCache,
}

/// Real, non-fabricated progress update emitted by cooperative core operations.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OperationProgress {
    pub stage: OperationStage,
    pub processed: usize,
    pub total: Option<usize>,
    pub elapsed_ms: u64,
}

/// Internal monitor handling cooperative cancellation checks and throttled progress emission.
pub(crate) struct OperationMonitor<'a> {
    started_at: Instant,
    cancel: Option<&'a CancellationFlag>,
    on_progress: Option<&'a (dyn Fn(OperationProgress) + Send + Sync)>,
    last_stage: Option<OperationStage>,
    last_emitted_processed: usize,
    last_emitted_total: Option<usize>,
    emit_interval: usize,
}

impl<'a> OperationMonitor<'a> {
    pub(crate) fn new(
        cancel: Option<&'a CancellationFlag>,
        on_progress: Option<&'a (dyn Fn(OperationProgress) + Send + Sync)>,
    ) -> Self {
        Self {
            started_at: Instant::now(),
            cancel,
            on_progress,
            last_stage: None,
            last_emitted_processed: 0,
            last_emitted_total: None,
            emit_interval: DEFAULT_PROGRESS_INTERVAL,
        }
    }

    pub(crate) fn cancellation(&self) -> Option<&'a CancellationFlag> {
        self.cancel
    }

    pub(crate) fn check_cancelled(&self) -> Result<(), CoreError> {
        if let Some(flag) = self.cancel {
            flag.check()?;
        }
        Ok(())
    }

    pub(crate) fn report(
        &mut self,
        stage: OperationStage,
        processed: usize,
        total: Option<usize>,
        force: bool,
    ) {
        let Some(callback) = self.on_progress else {
            return;
        };

        let stage_changed = self.last_stage != Some(stage);
        let duplicate = !stage_changed
            && self.last_emitted_processed == processed
            && self.last_emitted_total == total;
        if duplicate {
            return;
        }

        let interval_reached =
            processed.saturating_sub(self.last_emitted_processed) >= self.emit_interval;
        let final_item_reached = total
            .is_some_and(|t| processed >= t && (self.last_emitted_processed < t || stage_changed));

        if !force && !stage_changed && !interval_reached && !final_item_reached {
            return;
        }

        self.last_stage = Some(stage);
        self.last_emitted_processed = processed;
        self.last_emitted_total = total;

        let elapsed_ms = u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        callback(OperationProgress {
            stage,
            processed,
            total,
            elapsed_ms,
        });
    }
}
