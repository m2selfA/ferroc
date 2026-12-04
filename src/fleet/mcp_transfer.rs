//! Local MCP-facing task surface for PREAPPROVED fleet rounds only.
//!
//! The relay/peer cannot mint authority here: every job, path, size and SHA come
//! from the local setup file, and a round only starts after the normal setup
//! handshake and relay ticket. No new service, listener or wire message.
use super::protocol::{Direction, device_digest};
#[cfg(any(windows, target_os = "linux"))]
use super::source_task_journal::SourceTaskJournal;
use super::{
    job::{LeaseProfile, MAX_IDEMPOTENCY_BYTES, MAX_PATH_BYTES},
    setup_config::SetupProvision,
    setup_lease::SetupLease,
    transfer_tasks::{TaskObservationScope, TaskSnapshot, TransferTasks},
    transport_driver::{
        ResumeExecution, TransferPlanSnapshot, run_leased_source, run_resumed_source,
    },
};
use crate::{protocol::ToolDefinition, runtime::Runtime};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot, watch};
use uuid::Uuid;

#[cfg(any(windows, target_os = "linux"))]
struct DirectoryTaskGuard(Option<Arc<super::directory_apply::DirectoryRoundBinding>>);
#[cfg(any(windows, target_os = "linux"))]
impl Drop for DirectoryTaskGuard {
    fn drop(&mut self) {
        if let Some(binding) = self.0.take() {
            binding.close();
        }
    }
}

/// One locally approved source round ready to be started on demand.
pub(crate) struct ApprovedStart {
    pub(crate) round: Uuid,
    pub(crate) task: Uuid,
}

/// Handoff from the live session to the waiting task: the SAME authenticated
/// owner, its connection token and a plain copy of the local transfer plan.
pub(crate) enum SourceOwner {
    Fresh(Box<SetupLease>),
    Recovery(Box<super::setup_resume::ResumeSetupLease>),
}
impl SourceOwner {
    fn matches_local_round(&self, info: &super::setup_config::ProvisionedRound) -> bool {
        let (grant, role, closed) = match self {
            Self::Fresh(owner) => (owner.grant(), owner.role(), owner.is_closed()),
            Self::Recovery(owner) => (owner.grant(), owner.role(), owner.is_closed()),
        };
        if closed || role != Direction::SourceToTarget || grant.digest() != info.proposal.digest() {
            return false;
        }
        match (self, info.recovery.as_ref()) {
            (Self::Fresh(_), None) => true,
            (Self::Recovery(owner), Some(recovery)) => {
                recovery.condition(&info.proposal).is_ok_and(|expected| {
                    owner
                        .condition()
                        .is_some_and(|actual| actual.digest() == expected.digest())
                })
            }
            _ => false,
        }
    }
}
pub(crate) struct SourceHandoff {
    pub(crate) owner: SourceOwner,
    pub(crate) token: String,
    pub(crate) plan: TransferPlanSnapshot,
    pub(crate) stop: watch::Receiver<bool>,
}

/// Explicit request fields for a locally approved source job. This is a
/// selector, not an issuer: every value must match exactly one preapproved
/// round before the existing task path can be entered.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TransferRequest {
    pub(crate) source_device_id: String,
    pub(crate) target_device_id: String,
    pub(crate) source_path: String,
    pub(crate) destination_path: String,
    pub(crate) idempotency_key: String,
    #[serde(default)]
    pub(crate) timeout_ms: Option<u64>,
}
impl TransferRequest {
    fn validate(&self) -> Result<([u8; 32], [u8; 32])> {
        let source = device_digest(&self.source_device_id)?;
        let target = device_digest(&self.target_device_id)?;
        ensure!(source != target, "source and target devices must differ");
        for path in [&self.source_path, &self.destination_path] {
            ensure!(
                !path.is_empty()
                    && path.len() <= MAX_PATH_BYTES
                    && !path.chars().any(char::is_control),
                "invalid transfer request path"
            );
        }
        ensure!(
            !self.idempotency_key.is_empty()
                && self.idempotency_key.len() <= MAX_IDEMPOTENCY_BYTES
                && self
                    .idempotency_key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b)),
            "invalid transfer request idempotency key"
        );
        Ok((source, target))
    }
    fn budget(&self) -> Result<Duration> {
        let millis = self.timeout_ms.unwrap_or(300_000);
        ensure!((1..=300_000).contains(&millis), "invalid transfer budget");
        Ok(Duration::from_millis(millis))
    }
}

/// Bounded local registry. Holds no raw records and never serializes a lease.
#[cfg(test)]
#[path = "mcp_transfer_tests.rs"]
mod tests;

pub(crate) struct McpTransfer {
    runtime: std::sync::Weak<Runtime>,
    tasks: TransferTasks,
    cooperative_cancel: bool,
    pub(crate) rounds: Arc<super::local_rounds::LocalRoundRegistry>,
    starts_tx: mpsc::UnboundedSender<ApprovedStart>,
    starts_rx: Mutex<Option<mpsc::UnboundedReceiver<ApprovedStart>>>,
    waiters: Mutex<HashMap<Uuid, oneshot::Sender<SourceHandoff>>>,
    active: Mutex<HashMap<Uuid, Uuid>>,
    #[cfg(any(windows, target_os = "linux"))]
    source_task_journal: Option<Arc<SourceTaskJournal>>,
}

impl McpTransfer {
    pub(crate) fn read_remote_history_report(
        &self,
        request_id: Uuid,
    ) -> Result<Option<super::source_task_journal::SourceRemoteHistoryReport>> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.source_task_journal
                .as_ref()
                .context("source task database not configured")?
                .get_remote_history_report(request_id)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = request_id;
            anyhow::bail!("source remote history unsupported on this platform")
        }
    }

    pub(crate) fn read_history_query(
        &self,
        selector: super::history_query::HistoryTaskSelector,
    ) -> Result<(
        super::source_task_journal::SourceTaskHistory,
        super::source_task_journal::SourceDatabaseBinding,
    )> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.source_task_journal
                .as_ref()
                .context("current source history not configured")?
                .read_history_query_bound(selector)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = selector;
            anyhow::bail!("native history query unsupported on this platform")
        }
    }
    pub(crate) fn open(
        runtime: &Arc<Runtime>,
        provision: Arc<SetupProvision>,
        capacity: usize,
        directory_source: bool,
    ) -> Result<Arc<Self>> {
        ensure!(capacity > 0, "invalid fleet MCP capacity");
        if directory_source {
            #[cfg(any(windows, target_os = "linux"))]
            provision.validate_directory_source_tasks()?;
            #[cfg(not(any(windows, target_os = "linux")))]
            anyhow::bail!("directory source tasks unsupported on this platform");
        }
        let plan = provision.transfer().context("no local transfer plan")?;
        ensure!(plan.mcp(), "MCP transfer not enabled locally");
        #[cfg(any(windows, target_os = "linux"))]
        let source_task_journal = plan
            .source_task_db()
            .map(SourceTaskJournal::open)
            .transpose()?
            .map(Arc::new);
        let rounds = provision.local_round_registry();
        let original = rounds.sources()?;
        ensure!(
            directory_source || !original.is_empty(),
            "MCP transfer needs at least one source round"
        );
        for round in &original {
            ensure!(
                round.proposal.lease_profile() == LeaseProfile::SingleOwner,
                "MCP transfer requires the single-owner profile"
            );
        }
        let (starts_tx, starts_rx) = mpsc::unbounded_channel();
        Ok(Arc::new(Self {
            runtime: Arc::downgrade(runtime),
            tasks: TransferTasks::new(capacity.min(8))?,
            cooperative_cancel: plan.cooperative_cancel(),
            rounds,
            starts_tx,
            starts_rx: Mutex::new(Some(starts_rx)),
            waiters: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
            #[cfg(any(windows, target_os = "linux"))]
            source_task_journal,
        }))
    }
    pub(crate) fn check_native_source_admission(
        &self,
        proposal: &super::job::ValidatedGrant,
        scope: Option<&super::transfer_tasks::DirectoryTaskScope>,
    ) -> Result<()> {
        ensure!(
            !self.starts_tx.is_closed(),
            "native source task connection is gone"
        );
        match scope {
            Some(scope) => {
                self.tasks
                    .check_directory_task(scope, proposal, Duration::from_millis(1))
            }
            None => self
                .tasks
                .check_batch(std::slice::from_ref(proposal), Duration::from_millis(1)),
        }
    }
    /// The Runtime installs this SAME table as its lifecycle attachment.
    pub(crate) fn task_table(&self) -> TransferTasks {
        self.tasks.clone()
    }
    /// Hand the single receiver to the live session; only the first caller gets it.
    pub(crate) fn take_starts(&self) -> Option<mpsc::UnboundedReceiver<ApprovedStart>> {
        self.starts_rx
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
    /// Resolve explicit request fields against exactly one locally approved
    /// source round. No grant, route ticket, target permission or task identity
    /// is minted from the request.
    pub(crate) fn send_file_request(&self, request: TransferRequest) -> Result<Uuid> {
        let (source, target) = request.validate()?;
        let budget = request.budget()?;
        let matching = self
            .rounds
            .sources()?
            .into_iter()
            .filter(|info| {
                let job = info.proposal.job();
                job.source_device == source
                    && job.target_device == target
                    && job.source_path == request.source_path
                    && job.destination_path == request.destination_path
                    && job.idempotency_key == request.idempotency_key
            })
            .map(|round| round.id)
            .collect::<Vec<_>>();
        ensure!(
            matching.len() == 1,
            "request does not match exactly one locally approved source round"
        );
        self.send_file(matching[0], budget)
    }

    /// Start a preapproved SOURCE round. Returns the local task id immediately;
    /// the task remains queued until the session delivers the authenticated owner.
    pub(crate) fn send_file(&self, round: Uuid, budget: Duration) -> Result<Uuid> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?;
        self.check_registration(&[round], budget, &active)?;
        let task = self.register(round, budget, &mut active)?;
        drop(active);
        if let Err(error) = self.queue(round, task) {
            let _ = self.tasks.request_cancel(task);
            self.abandon(round);
            return Err(error);
        }
        Ok(task)
    }
    /// Register a task without starting it. Used by the sequential batch so a
    /// second target host admission cannot race the first on one Runtime.
    fn register(
        &self,
        round: Uuid,
        budget: Duration,
        active: &mut HashMap<Uuid, Uuid>,
    ) -> Result<Uuid> {
        ensure!(
            !budget.is_zero() && budget <= Duration::from_secs(300),
            "invalid transfer budget"
        );
        let info = self.rounds.source(round)?;
        let job_digest = info.proposal.grant().job_digest;
        ensure!(!active.contains_key(&round), "round already started");
        let (tx, rx) = oneshot::channel();
        let runtime = self.runtime.clone();
        let recovery = info.recovery.clone();
        let cooperative = self.cooperative_cancel;
        #[cfg(any(windows, target_os = "linux"))]
        let source_journal = self.source_task_journal.clone();
        #[cfg(any(windows, target_os = "linux"))]
        let directory_guard = DirectoryTaskGuard(info.directory.clone());
        let scope = {
            #[cfg(any(windows, target_os = "linux"))]
            {
                info.directory.as_ref().and_then(|d| d.task_scope())
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            {
                None
            }
        };
        let task=self.tasks.launch_scoped(info.proposal.clone(),budget,cooperative,scope,move|cancel|async move {
            #[cfg(any(windows,target_os="linux"))]
            let _directory_guard=directory_guard;
            let handoff:SourceHandoff=if cooperative {
                tokio::select!{biased;_=cancel.wait()=>anyhow::bail!("cancelled before source handoff"), result=rx=>result.context("transfer owner was never delivered")?}
            }else{rx.await.context("transfer owner was never delivered")?};
            let runtime=runtime.upgrade().context("Runtime gone")?;
            match (handoff.owner,recovery) {
                (SourceOwner::Fresh(owner),None) if cooperative=>{
                    Box::pin(super::transport_driver::run_leased_source_cooperative(runtime,*owner,handoff.token,handoff.plan,budget,handoff.stop,cancel)).await
                }
                (SourceOwner::Fresh(owner),None)=>{
                    Box::pin(run_leased_source(runtime,*owner,handoff.token,handoff.plan,budget,handoff.stop)).await.map(super::relay_io::SourceStopOutcome::Completed)
                }
                (SourceOwner::Recovery(owner),Some(recovery))=>{
                    let execution=ResumeExecution::new(recovery);
                    #[cfg(any(windows,target_os="linux"))]
                    let execution=execution.with_source_journal(source_journal);
                    if cooperative {
                        Box::pin(super::transport_driver::run_resumed_source_cooperative(runtime,*owner,handoff.token,handoff.plan,execution.with_cooperative_cancel(cancel),budget,handoff.stop)).await
                    }else{
                        Box::pin(run_resumed_source(runtime,*owner,handoff.token,handoff.plan,execution,budget,handoff.stop)).await.map(super::relay_io::SourceStopOutcome::Completed)
                    }
                }
                _=>anyhow::bail!("MCP source handoff mode mismatch"),
            }
        })?;
        ensure!(
            self.waiters
                .lock()
                .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?
                .insert(round, tx)
                .is_none(),
            "round waiter already present"
        );
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(journal) = &self.source_task_journal {
            let snapshot = self.tasks.get(task)?;
            if let Err(error) = journal.record(&snapshot, job_digest) {
                self.waiters
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&round);
                let _ = self.tasks.request_cancel(task);
                return Err(error);
            }
            let journal = Arc::clone(journal);
            let tasks = self.tasks.clone();
            tokio::spawn(async move {
                if let Ok(snapshot) = tasks.wait(task).await {
                    let _ = journal.record(&snapshot, job_digest);
                }
            });
        }
        active.insert(round, task);
        Ok(task)
    }
    fn check_registration(
        &self,
        rounds: &[Uuid],
        budget: Duration,
        active: &HashMap<Uuid, Uuid>,
    ) -> Result<()> {
        let mut grants = Vec::with_capacity(rounds.len());
        for round in rounds {
            ensure!(!active.contains_key(round), "round already started");
            let info = self.rounds.source(*round)?;
            #[cfg(any(windows, target_os = "linux"))]
            if let Some(directory) = &info.directory {
                let runtime = self.runtime.upgrade().context("Runtime gone")?;
                directory.check(
                    &runtime,
                    &info.proposal,
                    super::setup_config::RoleFile::Source,
                )?;
            }
            if info.recovery.is_some() {
                #[cfg(any(windows, target_os = "linux"))]
                {
                    let recovery = info
                        .recovery
                        .as_ref()
                        .context("local recovery selection missing")?;
                    self.source_task_journal
                        .as_ref()
                        .context("MCP recovery source journal missing")?
                        .check_recovery_start(&recovery.source_history_input(&info.proposal)?)?;
                }
                #[cfg(not(any(windows, target_os = "linux")))]
                anyhow::bail!("MCP recovery unsupported");
            }
            grants.push(info.proposal.clone());
        }
        #[cfg(any(windows, target_os = "linux"))]
        for round in rounds {
            let info = self.rounds.source(*round)?;
            if let Some(scope) = info.directory.as_ref().and_then(|d| d.task_scope()) {
                ensure!(
                    rounds.len() == 1,
                    "directory tasks use sequential source coordinator, not legacy round batches"
                );
                return self
                    .tasks
                    .check_directory_task(scope, &info.proposal, budget);
            }
        }
        self.tasks.check_batch(&grants, budget)
    }
    /// Recheck both before enqueue and immediately before the session consumes
    /// an enqueued command. Cancel still cannot roll back setup already begun.
    pub(crate) fn start_allowed(&self, round: Uuid, task: Uuid) -> bool {
        self.active
            .lock()
            .map(|active| active.get(&round) == Some(&task))
            .unwrap_or(false)
            && self.tasks.get(task).is_ok_and(|s| {
                matches!(
                    s.phase,
                    super::transfer_tasks::TaskPhase::Queued
                        | super::transfer_tasks::TaskPhase::Running
                )
            })
    }
    fn queue(&self, round: Uuid, task: Uuid) -> Result<()> {
        ensure!(
            self.start_allowed(round, task),
            "transfer task stopped before setup"
        );
        if self.starts_tx.send(ApprovedStart { round, task }).is_err() {
            self.abandon(round);
            anyhow::bail!("fleet session is not running");
        }
        Ok(())
    }
    /// Batch variant over preapproved rounds. It registers all ids immediately
    /// but starts them ONE AT A TIME, waiting for each terminal task before the
    /// next. This is NOT a directory diff: no manifest, scan, overwrite, delete
    /// or per-file field re-observation. A failure stops the remaining starts.
    pub(crate) fn sync_dir(
        self: &Arc<Self>,
        rounds: &[Uuid],
        budget: Duration,
    ) -> Result<Vec<Uuid>> {
        ensure!(
            (1..=8).contains(&rounds.len()),
            "sync_dir needs 1..=8 preapproved rounds"
        );
        for round in rounds {
            let info = self.rounds.source(*round)?;
            ensure!(
                info.recovery.is_none(),
                "MCP recovery requires a single send_file round"
            );
            ensure!(
                !info.dynamic,
                "native fresh approval requires a single send_file round"
            );
        }
        let mut unique = std::collections::HashSet::new();
        ensure!(
            rounds.iter().all(|r| unique.insert(*r)),
            "sync_dir rounds must be unique"
        );
        let mut active = self
            .active
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?;
        self.check_registration(rounds, budget, &active)?;
        let mut pairs = Vec::with_capacity(rounds.len());
        for round in rounds {
            match self.register(*round, budget, &mut active) {
                Ok(id) => pairs.push((*round, id)),
                Err(error) => {
                    drop(active);
                    for (registered, id) in pairs {
                        let _ = self.tasks.request_cancel(id);
                        self.abandon(registered);
                    }
                    return Err(error);
                }
            }
        }
        drop(active);
        let ids = pairs.iter().map(|(_, id)| *id).collect::<Vec<_>>();
        let this = Arc::clone(self);
        // A failing task leaves the rest registered but unstarted. Report the
        // failure locally and mark the remaining waiters as abandoned so they
        // fail instead of hanging; no remote cleanup or debt release is claimed.
        tokio::spawn(async move {
            let mut rest = pairs.into_iter();
            while let Some((round, task)) = rest.next() {
                if this.queue(round, task).is_err() {
                    this.abandon(round);
                    for (later, _) in rest {
                        this.abandon(later);
                    }
                    break;
                }
                // A cancel counts like a failure: later rounds must not start
                // after the operator stopped the batch. They are withdrawn so
                // their waiters fail instead of hanging until session end.
                let stop = match this.tasks.wait(task).await {
                    Ok(snapshot) => {
                        snapshot.failure.is_some()
                            || snapshot.phase
                                != super::transfer_tasks::TaskPhase::PeerReportedCompleted
                    }
                    Err(_) => true,
                };
                if stop {
                    this.abandon(round);
                    for (later, _) in rest {
                        this.abandon(later);
                    }
                    break;
                }
            }
        });
        Ok(ids)
    }
    /// Deliver the live owner to the waiting task. Returns false when the task is
    /// already gone (cancelled/failed); the caller then closes the owner.
    pub(crate) fn deliver(&self, round: Uuid, handoff: SourceHandoff) -> bool {
        let task = self
            .active
            .lock()
            .ok()
            .and_then(|active| active.get(&round).copied());
        let allowed = task.is_some_and(|task| self.start_allowed(round, task))
            && self
                .rounds
                .source(round)
                .is_ok_and(|info| handoff.owner.matches_local_round(&info));
        if !allowed {
            self.abandon(round);
            return false;
        }
        let sender = self
            .waiters
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&round);
        match sender {
            Some(tx) => tx.send(handoff).is_ok(),
            None => false,
        }
    }
    /// Observe only this Runtime's retained task table, never historical DTOs.
    /// The session tracks this observer in its existing transfer JoinSet.
    #[cfg(test)]
    pub(crate) async fn wait_current_completion(
        &self,
        task: Uuid,
    ) -> Result<super::source::PeerCommitObservation> {
        match self.wait_current_outcome(task).await? {
            super::transport_driver::TransferOutcome::SourceObserved(o) => Ok(*o),
            _ => anyhow::bail!("test completion observer requires a receipt"),
        }
    }
    pub(crate) async fn wait_current_outcome(
        &self,
        task: Uuid,
    ) -> Result<super::transport_driver::TransferOutcome> {
        let snapshot = self.tasks.wait(task).await?;
        ensure!(
            snapshot.observation_scope == TaskObservationScope::CurrentRuntime
                && snapshot.source_history.is_none(),
            "MCP task requires current Runtime observation"
        );
        if snapshot.phase == super::transfer_tasks::TaskPhase::PeerReportedCompleted
            && snapshot.failure.is_none()
        {
            return snapshot
                .peer_observation
                .map(|o| super::transport_driver::TransferOutcome::SourceObserved(Box::new(o)))
                .context("MCP source task has no live peer observation");
        }
        if self.cooperative_cancel
            && snapshot.phase == super::transfer_tasks::TaskPhase::Interrupted
            && snapshot.failure == Some(super::transfer_tasks::TaskFailure::LocalStop)
            && let Some(o) = snapshot.peer_stop_observation
        {
            return Ok(
                super::transport_driver::TransferOutcome::SourceStoppedRetained(Box::new(o)),
            );
        }
        anyhow::bail!("MCP source task did not complete or authenticate peer stop")
    }
    /// Setup failed or the owner never became usable: drop the waiter so the
    /// task reports failure instead of hanging.
    pub(crate) fn abandon(&self, round: Uuid) {
        let _ = self
            .waiters
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&round);
        let _ = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&round);
    }
    fn historical_snapshot(history: super::source_task_journal::SourceTaskHistory) -> TaskSnapshot {
        TaskSnapshot {
            id: history.task_id,
            observation_scope: TaskObservationScope::SourceHistory,
            transfer_id: history.transfer_id,
            file_id: history.file_id,
            phase: history.phase,
            planned_bytes: history.planned_bytes,
            encoded_bytes: history.encoded_bytes,
            peer_reported_coverage_bytes: history.peer_reported_coverage_bytes,
            peer_reported_committed_bytes: history.peer_reported_committed_bytes,
            peer_observation: None,
            peer_stop_observation: None,
            failure: history.failure,
            remote_cleanup_confirmed: history.remote_cleanup_confirmed,
            source_history: Some(history),
        }
    }

    pub(crate) fn get(&self, id: Uuid) -> Result<TaskSnapshot> {
        match self.tasks.get(id) {
            Ok(snapshot) => Ok(snapshot),
            Err(memory_error) => {
                #[cfg(any(windows, target_os = "linux"))]
                if let Some(journal) = &self.source_task_journal
                    && let Some(history) = journal.get(id)?
                {
                    return Ok(Self::historical_snapshot(history));
                }
                Err(memory_error)
            }
        }
    }

    /// Read source-side history by stable job keys after a task id is no
    /// longer available. This remains local and historical; it cannot query or
    /// reconstruct a target receipt or live peer observation.
    pub(crate) fn get_by_job(&self, transfer_id: Uuid, file_id: Uuid) -> Result<TaskSnapshot> {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(journal) = &self.source_task_journal
            && let Some(history) = journal.get_by_job(transfer_id, file_id)?
        {
            return Ok(Self::historical_snapshot(history));
        }
        anyhow::bail!("unknown source task job")
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn record_bound_cancel(&self, round: Uuid) {
        let Ok(info) = self.rounds.source(round) else {
            return;
        };
        let Some(recovery) = info.recovery.as_ref() else {
            return;
        };
        let Ok(true) = recovery.bound_operation(&info.proposal) else {
            return;
        };
        let Some(journal) = self.source_task_journal.as_ref() else {
            return;
        };
        if let Ok(input) = recovery.source_history_input(&info.proposal) {
            let _ = journal.record_local_cancel(&input);
        }
    }
    pub(crate) fn cancel(&self, id: Uuid) -> Result<bool> {
        let cancelled = self.tasks.request_cancel(id)?;
        if cancelled {
            let round = self
                .active
                .lock()
                .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?
                .iter()
                .find_map(|(round, task)| (*task == id).then_some(*round));
            if let Some(round) = round {
                self.waiters
                    .lock()
                    .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?
                    .remove(&round);
                #[cfg(any(windows, target_os = "linux"))]
                self.record_bound_cancel(round);
            }
        }
        Ok(cancelled)
    }
    /// Cancel by preapproved round id. Also withdraws a not-yet-delivered
    /// waiter so a later owner delivery is refused and closed by the session
    /// instead of starting DATA after the operator cancelled. Returns false for
    /// an unstarted/already-terminal task or repeated request; unknown rounds error.
    pub(crate) fn cancel_round(&self, round: Uuid) -> Result<bool> {
        self.rounds.source(round)?;
        let task = self
            .active
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?
            .get(&round)
            .copied();
        let cancelled = match task {
            Some(id) => self.tasks.request_cancel(id)?,
            None => false,
        };
        let _withdrawn = self
            .waiters
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?
            .remove(&round)
            .is_some();
        #[cfg(any(windows, target_os = "linux"))]
        if cancelled {
            self.record_bound_cancel(round);
        }
        Ok(cancelled)
    }
    /// Cancel every task of one sequential batch that has not settled. Later
    /// rounds in the batch are withdrawn so they cannot start after a cancel.
    pub(crate) fn cancel_batch(&self, rounds: &[Uuid]) -> Result<usize> {
        ensure!(
            (1..=8).contains(&rounds.len()),
            "cancel batch needs 1..=8 rounds"
        );
        let mut unique = std::collections::HashSet::new();
        for round in rounds {
            ensure!(unique.insert(*round), "cancel batch rounds must be unique");
            self.rounds.source(*round)?;
        }
        let mut n = 0;
        for round in rounds {
            if self.cancel_round(*round)? {
                n += 1;
            }
        }
        Ok(n)
    }
    /// This session cannot resume its one-shot task queue. Stop admission and
    /// drain actual MCP workers, not only pending waiters or session observers.
    /// Terminal observations remain readable; remote cleanup is not implied.
    pub(crate) async fn stop_session(&self) -> Result<()> {
        self.tasks.shutdown().await?;
        self.waiters
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP transfer waiters poisoned"))?
            .clear();
        self.active
            .lock()
            .map_err(|_| anyhow::anyhow!("MCP transfer registry poisoned"))?
            .clear();
        Ok(())
    }
}

pub(crate) fn tool_definitions() -> Vec<ToolDefinition> {
    let s = serde_json::json!({"type":"string"});
    let n = serde_json::json!({"type":"integer"});
    vec![
        ToolDefinition {
            name: "send_file".into(),
            description: "Start one locally approved source round: fresh or one explicitly configured recovery. Select by roundId or exact device/path/idempotency fields; no grants or target authority are minted.".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"roundId":s,"sourceDeviceId":s,"targetDeviceId":s,"sourcePath":s,"destinationPath":s,"idempotencyKey":s,"timeoutMs":n},"oneOf":[{"required":["roundId"]},{"required":["sourceDeviceId","targetDeviceId","sourcePath","destinationPath","idempotencyKey"]}]}),
        },
        ToolDefinition {
            name: "sync_dir".into(),
            description: "Start 1..=8 preapproved fresh source rounds. Recovery uses single send_file; this is not a directory scan, diff, overwrite or delete.".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"rounds":{"type":"array","items":s,"minItems":1,"maxItems":8},"timeoutMs":n},"required":["rounds"]}),
        },
        ToolDefinition {
            name: "transfer_get".into(),
            description: "Read a local task snapshot by taskId or transferId+fileId, or one persisted source remote-history report by historyRequestId (requires sourceTaskDb). The report is historical, not a network query or DATA ACK proof.".into(),
            input_schema: serde_json::json!({
                "type":"object",
                "properties":{"taskId":s,"transferId":s,"fileId":s,"historyRequestId":s},
                "oneOf":[
                    {"required":["taskId"],"not":{"required":["historyRequestId"]}},
                    {"required":["transferId","fileId"],"not":{"required":["historyRequestId"]}},
                    {"required":["historyRequestId"],"properties":{"historyRequestId":s},"additionalProperties":false}
                ]
            }),
        },
        ToolDefinition {
            name: "transfer_cancel".into(),
            description: "Request local cancellation by taskId, or by preapproved roundId/rounds; no remote cleanup, rollback or debt release is implied.".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"taskId":s,"roundId":s,"rounds":{"type":"array","items":s,"minItems":1,"maxItems":8,"uniqueItems":true}},"oneOf":[{"required":["taskId"]},{"required":["roundId"]},{"required":["rounds"]}]}),
        },
    ]
}
