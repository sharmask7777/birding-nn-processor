//! Pure queue state model and lifecycle transitions.

use std::path::PathBuf;
use std::time::Instant;

use bird_workflow::{JobError, JobOutcome, Stage};

use crate::jobs::JobEvent;

/// Unique monotonic identifier assigned to each submitted job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(pub u64);

/// Lifecycle status of a single queue item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueStatus {
    /// Waiting for the single worker thread to start execution.
    Queued,
    /// Currently executing on the worker thread.
    Running,
    /// Completed successfully with sidecar written.
    Succeeded,
    /// Output image was written, but writing the sidecar failed.
    OutputSavedSidecarFailed {
        /// Path of the saved output file.
        output_path: PathBuf,
        /// Human-readable reason the sidecar write failed.
        message: String,
    },
    /// Failed before producing an output artifact.
    Failed(String),
    /// Cancelled before completion; no output artifact written.
    Cancelled,
}

impl QueueStatus {
    /// Returns `true` when the item has reached a final state.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded
                | Self::OutputSavedSidecarFailed { .. }
                | Self::Failed(_)
                | Self::Cancelled
        )
    }
}

/// A single entry in the UI job queue.
#[derive(Clone, Debug)]
pub struct QueueItem {
    /// Unique job identifier.
    pub id: JobId,
    /// Short display title (e.g. input filename).
    pub title: String,
    /// Brief summary of the workflow/preset/options.
    pub request_summary: String,
    /// Current lifecycle status.
    pub status: QueueStatus,
    /// Latest `(done, total)` progress pair, if reported.
    pub progress: Option<(u32, u32)>,
    /// Latest pipeline stage, if reported.
    pub stage: Option<Stage>,
    /// Elapsed wall-clock time in milliseconds.
    pub elapsed_ms: u64,
    /// Rough estimated remaining time in milliseconds, when computable.
    pub eta_ms: Option<u64>,
    /// Outcome populated on success.
    pub outcome: Option<JobOutcome>,
    started_at: Option<Instant>,
}

/// Pure, UI-thread-owned queue model updated solely from [`JobEvent`]s.
#[derive(Clone, Debug, Default)]
pub struct QueueModel {
    items: Vec<QueueItem>,
}

impl QueueModel {
    /// Creates an empty queue model.
    #[must_use]
    pub const fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Appends a new item in [`QueueStatus::Queued`].
    pub fn enqueue(&mut self, id: JobId, title: String, request_summary: String) {
        self.items.push(QueueItem {
            id,
            title,
            request_summary,
            status: QueueStatus::Queued,
            progress: None,
            stage: None,
            elapsed_ms: 0,
            eta_ms: None,
            outcome: None,
            started_at: None,
        });
    }

    /// Applies a single [`JobEvent`], ignoring unknown or already-terminal IDs.
    ///
    /// Returns `true` if an item was updated.
    pub fn apply(&mut self, event: JobEvent) -> bool {
        match event {
            JobEvent::Started(id) => {
                let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
                    return false;
                };
                if item.status != QueueStatus::Queued {
                    return false;
                }
                item.status = QueueStatus::Running;
                item.started_at = Some(Instant::now());
            }
            JobEvent::Progress(id, p) => {
                let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
                    return false;
                };
                if item.status.is_terminal() {
                    return false;
                }
                item.stage = Some(p.stage);
                item.progress = Some((p.done, p.total));
                if let Some(started) = item.started_at {
                    let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    item.elapsed_ms = elapsed;
                    if p.done > 0 && p.total > p.done {
                        let remaining = u64::from(p.total - p.done);
                        let done = u64::from(p.done);
                        item.eta_ms = Some(elapsed.saturating_mul(remaining) / done);
                    } else if p.total > 0 && p.done >= p.total {
                        item.eta_ms = Some(0);
                    } else {
                        item.eta_ms = None;
                    }
                }
            }
            JobEvent::Finished(id, result) => {
                let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
                    return false;
                };
                if item.status.is_terminal() {
                    return false;
                }
                if let Some(started) = item.started_at {
                    item.elapsed_ms =
                        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                }
                item.eta_ms = Some(0);
                match result {
                    Ok(outcome) => {
                        item.status = QueueStatus::Succeeded;
                        item.outcome = Some(outcome);
                    }
                    Err(JobError::Cancelled) => {
                        item.status = QueueStatus::Cancelled;
                    }
                    Err(JobError::SidecarFailed {
                        output_path,
                        message,
                    }) => {
                        item.status = QueueStatus::OutputSavedSidecarFailed {
                            output_path,
                            message,
                        };
                    }
                    Err(err) => {
                        item.status = QueueStatus::Failed(err.to_string());
                    }
                }
            }
        }
        true
    }

    /// Returns the first item still in [`QueueStatus::Queued`].
    #[must_use]
    pub fn next_pending(&self) -> Option<&QueueItem> {
        self.items
            .iter()
            .find(|item| item.status == QueueStatus::Queued)
    }

    /// Removes all items whose status is terminal.
    pub fn remove_finished(&mut self) {
        self.items.retain(|item| !item.status.is_terminal());
    }

    /// Returns all queue items in submission order.
    #[must_use]
    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    /// Looks up a queue item by [`JobId`].
    #[must_use]
    pub fn get(&self, id: JobId) -> Option<&QueueItem> {
        self.items.iter().find(|item| item.id == id)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bird_workflow::{JobError, JobKind, JobOutcome, JobProgress, Stage};

    use super::*;

    fn sample_outcome() -> JobOutcome {
        JobOutcome {
            output_path: PathBuf::from("out.tif"),
            sidecar_path: PathBuf::from("out.tif.birdproc.json"),
            warnings: Vec::new(),
            preview_source: Some(PathBuf::from("out.tif")),
        }
    }

    #[test]
    fn queue_lifecycle_transitions_and_ignores_stale_events() {
        let mut q = QueueModel::new();
        let id = JobId(1);
        q.enqueue(id, "bird.tif".into(), "Finish Faithful".into());
        assert_eq!(q.next_pending().map(|i| i.id), Some(id));

        assert!(q.apply(JobEvent::Started(id)));
        assert_eq!(q.get(id).map(|i| &i.status), Some(&QueueStatus::Running));
        assert!(q.next_pending().is_none());

        // Duplicate Started ignored.
        assert!(!q.apply(JobEvent::Started(id)));

        assert!(q.apply(JobEvent::Progress(
            id,
            JobProgress {
                job: JobKind::Finish,
                stage: Stage::Upscaling,
                done: 2,
                total: 4,
            },
        )));
        assert_eq!(q.get(id).and_then(|i| i.progress), Some((2, 4)));

        assert!(q.apply(JobEvent::Finished(id, Ok(sample_outcome()))));
        assert_eq!(q.get(id).map(|i| &i.status), Some(&QueueStatus::Succeeded));

        // Stale progress / duplicate finished ignored after terminal state.
        assert!(!q.apply(JobEvent::Progress(
            id,
            JobProgress {
                job: JobKind::Finish,
                stage: Stage::Writing,
                done: 4,
                total: 4,
            },
        )));
        assert!(!q.apply(JobEvent::Finished(id, Err(JobError::Cancelled))));
        assert_eq!(q.get(id).map(|i| &i.status), Some(&QueueStatus::Succeeded));

        q.remove_finished();
        assert!(q.items().is_empty());
    }

    #[test]
    fn sidecar_failure_maps_to_distinct_status() {
        let mut q = QueueModel::new();
        let id = JobId(2);
        q.enqueue(id, "bird.tif".into(), "Finish".into());
        assert!(q.apply(JobEvent::Started(id)));
        assert!(q.apply(JobEvent::Finished(
            id,
            Err(JobError::SidecarFailed {
                output_path: PathBuf::from("out.tif"),
                message: "disk full".into(),
            }),
        )));
        assert_eq!(
            q.get(id).map(|i| &i.status),
            Some(&QueueStatus::OutputSavedSidecarFailed {
                output_path: PathBuf::from("out.tif"),
                message: "disk full".into(),
            })
        );
    }

    #[test]
    fn unknown_job_id_is_ignored() {
        let mut q = QueueModel::new();
        assert!(!q.apply(JobEvent::Started(JobId(99))));
        assert!(!q.apply(JobEvent::Finished(JobId(99), Err(JobError::Cancelled))));
    }
}
