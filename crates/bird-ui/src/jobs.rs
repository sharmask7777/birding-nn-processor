//! Single-worker background job service with guaranteed lifecycle events and
//! non-deadlocking shutdown.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bird_core::CancelToken;
use bird_workflow::{JobError, JobOutcome, JobProgress, JobRequest, Stage, run_job};
use crossbeam_channel::{Sender, unbounded};

#[allow(unused_imports)]
pub use bird_workflow::JobKind;

use crate::queue::JobId;

const PROGRESS_COALESCE_INTERVAL: Duration = Duration::from_millis(50);

/// Lifecycle events delivered from the worker thread to the UI over an
/// unbounded `async_channel`.
#[derive(Clone, Debug)]
pub enum JobEvent {
    /// Emitted immediately before execution begins.
    Started(JobId),
    /// Coalesced progress update emitted during execution.
    Progress(JobId, JobProgress),
    /// Guaranteed terminal event emitted once per submitted job.
    Finished(JobId, Result<JobOutcome, JobError>),
}

/// Execution backend for [`JobService`].
pub trait JobExecutor: Send + Sync + 'static {
    /// Runs a single job synchronously on the worker thread.
    ///
    /// # Errors
    /// Returns [`JobError`] on failure or cancellation.
    fn execute(
        &self,
        request: JobRequest,
        cancel: CancelToken,
        progress: Box<dyn Fn(JobProgress) + Send>,
    ) -> Result<JobOutcome, JobError>;
}

/// Production executor delegating directly to `bird_workflow::run_job`.
#[derive(Debug, Default)]
pub struct ProductionExecutor;

impl JobExecutor for ProductionExecutor {
    fn execute(
        &self,
        request: JobRequest,
        cancel: CancelToken,
        progress: Box<dyn Fn(JobProgress) + Send>,
    ) -> Result<JobOutcome, JobError> {
        let mut cb = |p: JobProgress| progress(p);
        run_job(request, &cancel, &mut cb)
    }
}

enum Command {
    Submit {
        id: JobId,
        request: Box<JobRequest>,
        cancel: CancelToken,
    },
    Shutdown,
}

/// Handle to the single background inference worker.
///
/// Dropping `JobService` sets the shutdown flag, cancels every active and
/// queued [`CancelToken`], sends `Shutdown`, and joins the worker thread.
#[derive(Debug)]
pub struct JobService {
    cmd_tx: Sender<Command>,
    next_id: AtomicU64,
    shutdown: Arc<AtomicBool>,
    tokens: Arc<Mutex<HashMap<JobId, CancelToken>>>,
    worker: Option<JoinHandle<()>>,
}

impl JobService {
    /// Starts a single worker thread using `executor`.
    ///
    /// Returns the service handle and an unbounded event receiver that the UI
    /// can await without polling.
    #[must_use]
    pub fn start(executor: Arc<dyn JobExecutor>) -> (Self, async_channel::Receiver<JobEvent>) {
        let (cmd_tx, cmd_rx) = unbounded::<Command>();
        let (event_tx, event_rx) = async_channel::unbounded::<JobEvent>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let tokens: Arc<Mutex<HashMap<JobId, CancelToken>>> = Arc::new(Mutex::new(HashMap::new()));

        let worker_shutdown = Arc::clone(&shutdown);
        let worker_tokens = Arc::clone(&tokens);

        let worker = thread::spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    Command::Shutdown => break,
                    Command::Submit {
                        id,
                        request,
                        cancel,
                    } => {
                        if worker_shutdown.load(Ordering::Acquire) || cancel.is_cancelled() {
                            remove_token(&worker_tokens, id);
                            let _ = event_tx
                                .send_blocking(JobEvent::Finished(id, Err(JobError::Cancelled)));
                            continue;
                        }

                        let _ = event_tx.send_blocking(JobEvent::Started(id));

                        let progress_tx = event_tx.clone();
                        let last_sent = Mutex::new(ProgressThrottle::default());
                        let progress_cb = Box::new(move |p: JobProgress| {
                            let should_send = last_sent
                                .lock()
                                .map_or(true, |mut state| state.should_send(p.stage, p.done));
                            if should_send {
                                let _ = progress_tx.send_blocking(JobEvent::Progress(id, p));
                            }
                        });

                        let result = executor.execute(*request, cancel, progress_cb);
                        remove_token(&worker_tokens, id);
                        let _ = event_tx.send_blocking(JobEvent::Finished(id, result));
                    }
                }
            }
        });

        let service = Self {
            cmd_tx,
            next_id: AtomicU64::new(1),
            shutdown,
            tokens,
            worker: Some(worker),
        };
        (service, event_rx)
    }

    /// Enqueues a job for sequential execution and returns its [`JobId`].
    #[must_use]
    pub fn submit(&self, request: JobRequest) -> JobId {
        let id = JobId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let cancel = CancelToken::new();
        if let Ok(mut map) = self.tokens.lock() {
            map.insert(id, cancel.clone());
        }
        let _ = self.cmd_tx.send(Command::Submit {
            id,
            request: Box::new(request),
            cancel,
        });
        id
    }

    /// Immediately cancels a running or queued job by [`JobId`].
    pub fn cancel(&self, id: JobId) {
        if let Ok(map) = self.tokens.lock()
            && let Some(token) = map.get(&id)
        {
            token.cancel();
        }
    }
}

impl Drop for JobService {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Ok(map) = self.tokens.lock() {
            for token in map.values() {
                token.cancel();
            }
        }
        let _ = self.cmd_tx.send(Command::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn remove_token(tokens: &Mutex<HashMap<JobId, CancelToken>>, id: JobId) {
    if let Ok(mut map) = tokens.lock() {
        map.remove(&id);
    }
}

#[derive(Default)]
struct ProgressThrottle {
    stage: Option<Stage>,
    done: Option<u32>,
    time: Option<Instant>,
}

impl ProgressThrottle {
    fn should_send(&mut self, stage: Stage, done: u32) -> bool {
        let now = Instant::now();
        let changed = self.stage != Some(stage) || self.done != Some(done);
        let elapsed_ok = self
            .time
            .is_none_or(|t| now.duration_since(t) >= PROGRESS_COALESCE_INTERVAL);
        if changed || elapsed_ok {
            self.stage = Some(stage);
            self.done = Some(done);
            self.time = Some(now);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    use bird_core::RunPolicy;
    use bird_models::ExecutionProvider;
    use bird_workflow::{FinishOverrides, FinishRequest, JobOutcome};

    use super::*;

    fn dummy_request(name: &str) -> JobRequest {
        JobRequest::Finish(FinishRequest {
            input: PathBuf::from(name),
            output: Some(PathBuf::from("out.tif")),
            output_dir: None,
            preset_ref: None,
            preset_file: None,
            overrides: FinishOverrides::default(),
            mask: None,
            policy: RunPolicy::default(),
            execution_provider: ExecutionProvider::Cpu,
            model_dir: None,
        })
    }

    fn dummy_outcome(name: &str) -> JobOutcome {
        JobOutcome {
            output_path: PathBuf::from(name),
            sidecar_path: PathBuf::from(format!("{name}.birdproc.json")),
            warnings: Vec::new(),
            preview_source: Some(PathBuf::from(name)),
        }
    }

    struct SequentialExecutor {
        in_flight: AtomicUsize,
        max_in_flight: AtomicUsize,
        gate: crossbeam_channel::Receiver<()>,
        entered: crossbeam_channel::Sender<()>,
    }

    impl JobExecutor for SequentialExecutor {
        fn execute(
            &self,
            request: JobRequest,
            _cancel: CancelToken,
            _progress: Box<dyn Fn(JobProgress) + Send>,
        ) -> Result<JobOutcome, JobError> {
            let active = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(active, Ordering::SeqCst);
            let _ = self.entered.send(());
            let _ = self.gate.recv();
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            let name = match request {
                JobRequest::Finish(f) => f.input.to_string_lossy().into_owned(),
                JobRequest::Prepare(p) => p.input.to_string_lossy().into_owned(),
            };
            Ok(dummy_outcome(&name))
        }
    }

    #[test]
    fn two_jobs_run_sequentially() {
        let (gate_tx, gate_rx) = unbounded();
        let (entered_tx, entered_rx) = unbounded();
        let exec = Arc::new(SequentialExecutor {
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
            gate: gate_rx,
            entered: entered_tx,
        });
        let (svc, rx) = JobService::start(exec.clone());

        let id1 = svc.submit(dummy_request("a.tif"));
        let id2 = svc.submit(dummy_request("b.tif"));

        // First job enters and blocks.
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(
            rx.recv_blocking().unwrap(),
            JobEvent::Started(id) if id == id1
        ));
        // Second job must not have started yet.
        assert!(entered_rx.try_recv().is_err());

        // Release first job; it finishes and second starts.
        gate_tx.send(()).unwrap();
        assert!(matches!(
            rx.recv_blocking().unwrap(),
            JobEvent::Finished(id, Ok(_)) if id == id1
        ));
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(
            rx.recv_blocking().unwrap(),
            JobEvent::Started(id) if id == id2
        ));

        gate_tx.send(()).unwrap();
        assert!(matches!(
            rx.recv_blocking().unwrap(),
            JobEvent::Finished(id, Ok(_)) if id == id2
        ));
        assert_eq!(exec.max_in_flight.load(Ordering::SeqCst), 1);
    }

    struct CancellableExecutor {
        entered: crossbeam_channel::Sender<()>,
    }

    impl JobExecutor for CancellableExecutor {
        fn execute(
            &self,
            _request: JobRequest,
            cancel: CancelToken,
            _progress: Box<dyn Fn(JobProgress) + Send>,
        ) -> Result<JobOutcome, JobError> {
            let _ = self.entered.send(());
            while !cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            Err(JobError::Cancelled)
        }
    }

    #[test]
    fn cancel_running_and_queued_jobs() {
        let (entered_tx, entered_rx) = unbounded();
        let (svc, rx) = JobService::start(Arc::new(CancellableExecutor {
            entered: entered_tx,
        }));

        let id1 = svc.submit(dummy_request("run.tif"));
        let id2 = svc.submit(dummy_request("queued.tif"));

        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        // Cancel queued job BEFORE releasing running job.
        svc.cancel(id2);
        svc.cancel(id1);

        let mut events = Vec::new();
        for _ in 0..3 {
            events.push(rx.recv_blocking().unwrap());
        }

        assert!(matches!(events[0], JobEvent::Started(id) if id == id1));
        assert!(matches!(
            events[1],
            JobEvent::Finished(id, Err(JobError::Cancelled)) if id == id1
        ));
        // Queued job skips execution and emits Finished(Cancelled) directly.
        assert!(matches!(
            events[2],
            JobEvent::Finished(id, Err(JobError::Cancelled)) if id == id2
        ));
    }

    struct SpamExecutor;

    impl JobExecutor for SpamExecutor {
        fn execute(
            &self,
            _request: JobRequest,
            _cancel: CancelToken,
            progress: Box<dyn Fn(JobProgress) + Send>,
        ) -> Result<JobOutcome, JobError> {
            for i in 0..5_000 {
                progress(JobProgress {
                    job: JobKind::Finish,
                    stage: Stage::Upscaling,
                    done: i,
                    total: 5_000,
                });
            }
            Ok(dummy_outcome("spam.tif"))
        }
    }

    #[test]
    fn progress_spam_never_drops_terminal_events() {
        let (svc, rx) = JobService::start(Arc::new(SpamExecutor));
        let id = svc.submit(dummy_request("spam.tif"));

        let mut saw_started = false;
        let mut saw_finished = false;
        while let Ok(ev) = rx.recv_blocking() {
            match ev {
                JobEvent::Started(eid) if eid == id => saw_started = true,
                JobEvent::Finished(eid, Ok(_)) if eid == id => {
                    saw_finished = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_started);
        assert!(saw_finished);
    }

    #[test]
    fn drop_cancels_active_job_and_exits_cleanly() {
        let (entered_tx, entered_rx) = unbounded();
        let (svc, _rx) = JobService::start(Arc::new(CancellableExecutor {
            entered: entered_tx,
        }));
        let _id = svc.submit(dummy_request("blocking.tif"));
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        let start = Instant::now();
        drop(svc);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
