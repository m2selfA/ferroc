//! Bounded LOCAL background task ownership for the future MCP fleet backend.
//! Not enrollment, file admission, a network service, restart recovery or an MCP
//! entrypoint. The caller supplies a locally approved grant and the real worker.
//! Success accepts only an authenticated peer observation for that exact job;
//! it remains a peer statement, never proof of remote private IO.
#[path = "directory_task_scope.rs"]
mod directory;
pub(crate) use directory::DirectoryTaskScope;

use super::{
    job::{LeaseProfile, ValidatedGrant},
    peer_stop::PeerStopObservation,
    relay_io::SourceStopOutcome,
    source::PeerCommitObservation,
    sync_exec::CancelToken,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    future::Future,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskPhase {
    Queued,
    Running,
    CancelRequested,
    Interrupted,
    PeerReportedCompleted,
    Failed,
}
impl TaskPhase {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Interrupted | Self::PeerReportedCompleted | Self::Failed
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskFailure {
    WorkerFailed,
    WorkerDropped,
    ReceiptMismatch,
    LocalStop,
    TaskDeadline,
}
/// Where this query result was observed. Historical phase is descriptive,
/// never evidence that a worker is still running in the current Runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskObservationScope {
    CurrentRuntime,
    SourceHistory,
}
/// No payload, paths, device token or worker error text is exposed. Unknown
/// remote coverage is None, NOT zero; encoded bytes are not network bytes.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSnapshot {
    pub id: Uuid,
    pub observation_scope: TaskObservationScope,
    pub transfer_id: Uuid,
    pub file_id: Uuid,
    pub phase: TaskPhase,
    pub planned_bytes: u64,
    pub encoded_bytes: Option<u64>,
    pub peer_reported_coverage_bytes: Option<u64>,
    pub peer_reported_committed_bytes: Option<u64>,
    pub peer_observation: Option<PeerCommitObservation>,
    /// Current Runtime only. Retained-stop assertion, never historical receipt
    /// or proof of remote cleanup. Omitted when not actually authenticated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer_stop_observation: Option<PeerStopObservation>,
    pub failure: Option<TaskFailure>,
    /// False for local interruption, failure AND receipt acceptance: this
    /// registry does not perform or attest remote cleanup.
    pub remote_cleanup_confirmed: bool,
    /// Historical source-side record, including stable-key reads while a task
    /// remains in memory. Its recorded phase is not current worker liveness;
    /// it is not a live peer observation or proof of target settlement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_history: Option<super::source_task_journal::SourceTaskHistory>,
}
struct Entry {
    directory: Option<Uuid>,
    job_digest: [u8; 32],
    snapshot: Mutex<TaskSnapshot>,
    cancel: CancelToken,
    hard_stop: CancelToken,
    done: AtomicBool,
}
struct State {
    closed: bool,
    entries: BTreeMap<Uuid, Arc<Entry>>,
    directories: BTreeMap<Uuid, directory::DirectoryParent>,
}
struct Inner {
    capacity: usize,
    state: Mutex<State>,
    active: AtomicUsize,
    drained: Notify,
}
/// Retains terminal records until explicit forget. Unknown effects are never
/// automatically evicted to admit another task. Clones share one id space.
#[derive(Clone)]
pub struct TransferTasks {
    inner: Arc<Inner>,
}
impl TransferTasks {
    pub fn new(capacity: usize) -> Result<Self> {
        ensure!((1..=128).contains(&capacity), "invalid fleet task capacity");
        Ok(Self {
            inner: Arc::new(Inner {
                capacity,
                state: Mutex::new(State {
                    closed: false,
                    entries: BTreeMap::new(),
                    directories: BTreeMap::new(),
                }),
                active: AtomicUsize::new(0),
                drained: Notify::new(),
            }),
        })
    }
    /// Prevalidate one local MCP batch before any task factory is registered.
    /// The MCP caller serializes its registrations; shutdown may still win and
    /// cause a later launch to fail, in which case it must cancel earlier ids.
    pub(crate) fn check_batch(&self, expected: &[ValidatedGrant], budget: Duration) -> Result<()> {
        ensure!(
            !budget.is_zero() && budget <= Duration::from_secs(300),
            "invalid fleet task budget"
        );
        tokio::runtime::Handle::try_current()
            .context("fleet tasks need an active Tokio runtime")?;
        let state = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?;
        ensure!(!state.closed, "fleet tasks stopped");
        let ordinary = state
            .entries
            .values()
            .filter(|e| e.directory.is_none())
            .count();
        ensure!(
            expected.len() <= self.inner.capacity.saturating_sub(ordinary),
            "fleet task capacity exhausted"
        );
        let mut jobs = std::collections::BTreeSet::new();
        for grant in expected {
            ensure!(
                grant.lease_profile() == LeaseProfile::SingleOwner,
                "fleet task requires explicit local SingleOwner profile"
            );
            let digest = grant.grant().job_digest;
            ensure!(
                !state.directory_member(&digest),
                "directory job requires its original task scope"
            );
            ensure!(
                jobs.insert(digest)
                    && !state
                        .entries
                        .values()
                        .any(|entry| entry.job_digest == digest),
                "fleet task already registered for job"
            );
        }
        Ok(())
    }
    /// Local trusted backend API only. Task registration is not file/peer
    /// authorization. Capacity is reserved BEFORE the factory is ever invoked.
    /// The factory owns its worker futures; it must not detach IO elsewhere.
    /// A dropped task RPC observer does not cancel the owned worker.
    pub fn launch<F, W>(
        &self,
        expected: ValidatedGrant,
        budget: Duration,
        worker: W,
    ) -> Result<Uuid>
    where
        F: Future<Output = Result<PeerCommitObservation>> + Send + 'static,
        W: FnOnce(CancelToken) -> F + Send + 'static,
    {
        self.launch_inner(expected, budget, false, move |cancel| async move {
            worker(cancel).await.map(SourceStopOutcome::Completed)
        })
    }
    /// Explicit native task mode. User cancellation signals the owned worker and
    /// retains it for at most one existing send5s + stop5s window, always capped
    /// by the original task budget. Runtime shutdown still drops it promptly.
    pub fn launch_cooperative<F, W>(
        &self,
        expected: ValidatedGrant,
        budget: Duration,
        worker: W,
    ) -> Result<Uuid>
    where
        F: Future<Output = Result<SourceStopOutcome>> + Send + 'static,
        W: FnOnce(CancelToken) -> F + Send + 'static,
    {
        self.launch_inner(expected, budget, true, worker)
    }
    pub(crate) fn launch_inner<F, W>(
        &self,
        expected: ValidatedGrant,
        budget: Duration,
        cooperative: bool,
        worker: W,
    ) -> Result<Uuid>
    where
        F: Future<Output = Result<SourceStopOutcome>> + Send + 'static,
        W: FnOnce(CancelToken) -> F + Send + 'static,
    {
        self.launch_scoped(expected, budget, cooperative, None, worker)
    }
    pub(crate) fn launch_scoped<F, W>(
        &self,
        expected: ValidatedGrant,
        budget: Duration,
        cooperative: bool,
        scope: Option<&DirectoryTaskScope>,
        worker: W,
    ) -> Result<Uuid>
    where
        F: Future<Output = Result<SourceStopOutcome>> + Send + 'static,
        W: FnOnce(CancelToken) -> F + Send + 'static,
    {
        ensure!(
            expected.lease_profile() == LeaseProfile::SingleOwner,
            "fleet task requires explicit local SingleOwner profile"
        );
        ensure!(
            !budget.is_zero() && budget <= Duration::from_secs(300),
            "invalid fleet task budget"
        );
        let runtime = tokio::runtime::Handle::try_current()
            .context("fleet tasks need an active Tokio runtime")?;
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?;
        ensure!(!state.closed, "fleet tasks stopped");
        ensure!(
            !state
                .entries
                .values()
                .any(|v| v.job_digest == expected.grant().job_digest),
            "fleet task already registered for job"
        );
        let directory = if let Some(scope) = scope {
            self.directory_owner(scope)?;
            state.check_directory(scope.id, &expected)?;
            Some(scope.id)
        } else {
            ensure!(
                !state.directory_member(&expected.grant().job_digest),
                "directory job requires its original task scope"
            );
            ensure!(
                state
                    .entries
                    .values()
                    .filter(|e| e.directory.is_none())
                    .count()
                    < self.inner.capacity,
                "fleet task capacity exhausted"
            );
            None
        };
        let id = Uuid::new_v4();
        let entry = Arc::new(Entry {
            directory,
            job_digest: expected.grant().job_digest,
            snapshot: Mutex::new(TaskSnapshot {
                id,
                observation_scope: TaskObservationScope::CurrentRuntime,
                transfer_id: expected.job().transfer_id,
                file_id: expected.job().file_id,
                phase: TaskPhase::Queued,
                planned_bytes: expected.job().bytes_total,
                encoded_bytes: None,
                peer_reported_coverage_bytes: None,
                peer_reported_committed_bytes: None,
                peer_observation: None,
                peer_stop_observation: None,
                failure: None,
                remote_cleanup_confirmed: false,
                source_history: None,
            }),
            cancel: CancelToken::new(),
            hard_stop: CancelToken::new(),
            done: AtomicBool::new(false),
        });
        if let Some(parent) = directory {
            state
                .directories
                .get_mut(&parent)
                .expect("checked parent")
                .tasks
                .push(id);
        }
        state.entries.insert(id, entry.clone());
        self.inner.active.fetch_add(1, Ordering::AcqRel);
        // Construct outside the async block: even a never-polled/cancelled Tokio
        // task must drop this guard and release the active task count.
        let work = OwnedWork {
            worker: Some(worker),
            _operation: Operation {
                inner: self.inner.clone(),
                entry: entry.clone(),
            },
        };
        drop(state);
        runtime.spawn(async move {
            // Capture the WHOLE owner, not disjoint fields: this also orders
            // resource release for tasks the executor never gets to poll.
            let mut work = work;
            if entry.cancel.is_cancelled() {
                drop(work.worker.take());
                finish(
                    &entry,
                    TaskPhase::Interrupted,
                    None,
                    Some(TaskFailure::LocalStop),
                );
                return;
            }
            {
                let mut s = entry.snapshot.lock().expect("task snapshot");
                if s.phase != TaskPhase::CancelRequested {
                    s.phase = TaskPhase::Running;
                }
            }
            enum End {
                Observation(Box<PeerCommitObservation>),
                PeerStop(Box<PeerStopObservation>),
                Failed,
                Stop,
                Deadline,
            }
            // Inner scope ensures the losing worker is dropped BEFORE the
            // terminal status and drain count are published.
            let end = {
                let factory = work.worker.take().expect("task factory already consumed");
                let future = Box::pin(factory(entry.cancel.clone()));
                tokio::select! {
                    biased;
                    result = future => match result {
                        Ok(SourceStopOutcome::Completed(v)) => End::Observation(Box::new(v)),
                        Ok(SourceStopOutcome::PeerReportedStoppedRetained(v)) => End::PeerStop(Box::new(v)),
                        Err(_) if cooperative && entry.cancel.is_cancelled() => End::Stop,
                        Err(_) => End::Failed,
                    },
                    _ = entry.hard_stop.wait() => End::Stop,
                    _ = cooperative_cancel_limit(&entry.cancel, cooperative) => End::Stop,
                    _ = tokio::time::sleep(budget) => End::Deadline,
                }
            };
            match end {
                End::PeerStop(observation)=>{
                    if cooperative && entry.cancel.is_cancelled()
                        && observation.job_digest()==expected.grant().job_digest
                        && observation.binding()==&expected.grant().binding
                        && observation.bytes_received()<=expected.job().bytes_total
                        && observation.cleanup()==super::control::Cleanup::Retained {
                        let mut snapshot=entry.snapshot.lock().unwrap_or_else(|p|p.into_inner());
                        if !snapshot.phase.is_terminal() {
                            snapshot.phase=TaskPhase::Interrupted;
                            snapshot.peer_reported_coverage_bytes=Some(observation.bytes_received());
                            snapshot.peer_stop_observation=Some(*observation);
                            snapshot.failure=Some(TaskFailure::LocalStop);
                        }
                    } else {
                        finish(&entry,TaskPhase::Failed,None,Some(TaskFailure::ReceiptMismatch));
                    }
                }
                End::Observation(observation) => {
                    let receipt = observation.receipt();
                    if observation.job_digest() == expected.grant().job_digest
                        && observation.binding() == &expected.grant().binding
                        && receipt.size == expected.job().bytes_total
                        && receipt.sha256 == expected.job().sha256
                    {
                        finish(
                            &entry,
                            TaskPhase::PeerReportedCompleted,
                            Some(*observation),
                            None,
                        );
                    } else {
                        finish(
                            &entry,
                            TaskPhase::Failed,
                            None,
                            Some(TaskFailure::ReceiptMismatch),
                        );
                    }
                }
                End::Failed => finish(
                    &entry,
                    TaskPhase::Failed,
                    None,
                    Some(TaskFailure::WorkerFailed),
                ),
                End::Stop => finish(
                    &entry,
                    TaskPhase::Interrupted,
                    None,
                    Some(TaskFailure::LocalStop),
                ),
                End::Deadline => finish(
                    &entry,
                    TaskPhase::Interrupted,
                    None,
                    Some(TaskFailure::TaskDeadline),
                ),
            }
        });
        Ok(id)
    }
    fn entry(&self, id: Uuid) -> Result<Arc<Entry>> {
        self.inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?
            .entries
            .get(&id)
            .cloned()
            .context("unknown fleet task id")
    }
    pub fn get(&self, id: Uuid) -> Result<TaskSnapshot> {
        Ok(self
            .entry(id)?
            .snapshot
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task snapshot poisoned"))?
            .clone())
    }
    /// Bounded read-only observations for the local GUI. The returned copies do
    /// not own workers, change admission, cancel tasks, or grant file authority.
    pub(crate) fn snapshots(&self) -> Result<Vec<TaskSnapshot>> {
        let entries: Vec<_> = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?
            .entries
            .values()
            .cloned()
            .collect();
        entries
            .into_iter()
            .map(|entry| {
                entry
                    .snapshot
                    .lock()
                    .map_err(|_| anyhow::anyhow!("fleet task snapshot poisoned"))
                    .map(|snapshot| snapshot.clone())
            })
            .collect()
    }
    /// Observe terminal task state without owning/cancelling its execution.
    /// Timing out/dropping this observer leaves the admitted worker running.
    pub async fn wait(&self, id: Uuid) -> Result<TaskSnapshot> {
        let entry = self.entry(id)?;
        loop {
            let notified = self.inner.drained.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if entry.done.load(Ordering::Acquire) {
                return Ok(entry
                    .snapshot
                    .lock()
                    .map_err(|_| anyhow::anyhow!("fleet task snapshot poisoned"))?
                    .clone());
            }
            notified.await;
        }
    }
    /// Returns true only for a new local request, never a remote cancel ACK.
    /// Terminal observations are immutable and are not withdrawn by cancellation.
    pub fn request_cancel(&self, id: Uuid) -> Result<bool> {
        let entry = self.entry(id)?;
        let mut s = entry
            .snapshot
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task snapshot poisoned"))?;
        if s.phase.is_terminal() || entry.cancel.is_cancelled() {
            return Ok(false);
        }
        s.phase = TaskPhase::CancelRequested;
        entry.cancel.cancel();
        Ok(true)
    }
    /// Explicit forgetting only, after the owned future has dropped. Does not
    /// erase a target journal, delete files, release stage debt or permit resume.
    pub fn forget_finished(&self, id: Uuid) -> Result<()> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?;
        let entry = state.entries.get(&id).context("unknown fleet task id")?;
        ensure!(
            entry.done.load(Ordering::Acquire),
            "fleet task still active"
        );
        ensure!(
            entry.directory.is_none(),
            "directory task history cannot be forgotten"
        );
        state.entries.remove(&id);
        Ok(())
    }
    /// Close admission AND request cancellation without awaiting owned futures.
    /// Short bounded control operation; Runtime invokes it at its stop cut.
    pub(crate) fn stop_admission(&self) -> Result<()> {
        let entries = {
            let mut state = self
                .inner
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?;
            state.closed = true;
            state.entries.values().cloned().collect::<Vec<_>>()
        };
        for entry in entries {
            let mut s = entry
                .snapshot
                .lock()
                .map_err(|_| anyhow::anyhow!("fleet task snapshot poisoned"))?;
            if !s.phase.is_terminal() {
                s.phase = TaskPhase::CancelRequested;
                entry.hard_stop.cancel();
                entry.cancel.cancel();
            }
        }
        Ok(())
    }
    /// Permanent stop; drain only the futures this registry owns, not unrelated
    /// externally held host owners. Never call from one of this table's workers.
    /// Blocking IO still bounds cancellation latency.
    pub async fn shutdown(&self) -> Result<()> {
        self.stop_admission()?;
        loop {
            let notified = self.inner.drained.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.inner.active.load(Ordering::Acquire) == 0 {
                return Ok(());
            }
            notified.await;
        }
    }
}
async fn cooperative_cancel_limit(cancel: &CancelToken, cooperative: bool) {
    cancel.wait().await;
    if cooperative {
        // One already-admitted send and one bounded stop attempt. The outer
        // original task deadline and hard shutdown remain independent limits.
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

fn finish(
    entry: &Entry,
    phase: TaskPhase,
    observation: Option<PeerCommitObservation>,
    failure: Option<TaskFailure>,
) {
    let mut s = entry.snapshot.lock().unwrap_or_else(|p| p.into_inner());
    if s.phase.is_terminal() {
        return;
    }
    s.phase = phase;
    s.peer_reported_committed_bytes = observation.as_ref().map(|v| v.receipt().size);
    s.peer_observation = observation;
    s.failure = failure;
}
// Field drop order is deliberate: a never-polled task may still own live
// resources in its factory closure. Release those BEFORE marking drained.
struct OwnedWork<W> {
    worker: Option<W>,
    _operation: Operation,
}
struct Operation {
    inner: Arc<Inner>,
    entry: Arc<Entry>,
}
impl Drop for Operation {
    fn drop(&mut self) {
        finish(
            &self.entry,
            TaskPhase::Failed,
            None,
            Some(TaskFailure::WorkerDropped),
        );
        self.entry.done.store(true, Ordering::Release);
        self.inner.active.fetch_sub(1, Ordering::AcqRel);
        self.inner.drained.notify_waiters();
    }
}
