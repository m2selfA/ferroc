//! Agent-side bridge from an already authenticated lease owner to the EXISTING
//! source/target pumps. It adds no wire message, crypto or path authority: the
//! owner, its one-shot ticket and its approved grant are the only inputs.
//!
//! Ordering that must not change: the ticket is consumed into the real link
//! first; only then may records move into a window/receiver. On the target the
//! receiver future is dropped before `host.close()`. Nothing here publishes by
//! itself: the target pump performs the existing v9 settlement and the source
//! pump only reports an authenticated peer statement.
use super::control::Receipt;
#[cfg(any(windows, target_os = "linux"))]
use super::source_task_journal::{SourceRecoveryPhase, SourceTaskJournal};
#[cfg(any(windows, target_os = "linux"))]
use super::{
    host::FleetHost,
    inventory::InventoryLimits,
    relay_io::{run_resumed_target_with_checkpoints, run_target_with_renewal},
};
use super::{
    relay_io::{FleetLink, NoRenewal, run_source_with_renewal},
    setup_config::{RecoveryPlan, TransferPlan},
    setup_lease::SetupLease,
    source::PeerCommitObservation,
};
use crate::runtime::Runtime;
#[cfg(any(windows, target_os = "linux"))]
use anyhow::Context;
use anyhow::{Result, ensure};
#[cfg(any(windows, target_os = "linux"))]
use std::path::PathBuf;
use std::{sync::Arc, time::Duration};

/// Local outcome of one provisioned round. Never a claim about the peer's disk.
pub(crate) enum TransferOutcome {
    SourceObserved(Box<PeerCommitObservation>),
    SourceStoppedRetained(Box<super::peer_stop::PeerStopObservation>),
    #[cfg(any(windows, target_os = "linux"))]
    TargetSettled(Receipt),
    #[cfg(any(windows, target_os = "linux"))]
    TargetStoppedRetained {
        bytes_received: u64,
    },
}

/// One bounded JSON line with descriptive completion metadata only. Source
/// observations remain peer statements; neither role's log grants authority or
/// proves current file bytes. No paths, tickets, tokens or private keys appear.
fn log_completion(evidence: &str, job_digest: [u8; 32], receipt: &Receipt) {
    eprintln!(
        "{}",
        serde_json::json!({
            "event": "fleetTransferCompletion",
            "version": 1,
            "evidence": evidence,
            "jobDigest": job_digest,
            "receipt": receipt,
        })
    );
}

/// Plain local copy of the approved transfer settings (no secret material).
pub(crate) struct TransferPlanSnapshot {
    role: super::protocol::Direction,
    window_chunks: u8,
    cooperative_cancel: bool,
    linux_anonymous_stage: bool,
    retained_checkpoint_bytes: Option<u64>,
    #[cfg(any(windows, target_os = "linux"))]
    host_db: Option<PathBuf>,
    #[cfg(any(windows, target_os = "linux"))]
    source_task_db: Option<PathBuf>,
    #[cfg(any(windows, target_os = "linux"))]
    create_parents_below: Option<PathBuf>,
    #[cfg(any(windows, target_os = "linux"))]
    directory_scope: Option<Arc<super::directory_scope::DirectoryScopeFence>>,
}

/// Local execution context, never deserialized or reconstructed from history.
/// MCP supplies its existing source journal owner; stock execution opens its
/// explicitly configured source DB as before.
pub(crate) struct ResumeExecution {
    recovery: RecoveryPlan,
    cooperative_cancel: Option<super::sync_exec::CancelToken>,
    #[cfg(any(windows, target_os = "linux"))]
    source_journal: Option<Arc<SourceTaskJournal>>,
}
impl ResumeExecution {
    pub(crate) fn new(recovery: RecoveryPlan) -> Self {
        Self {
            recovery,
            cooperative_cancel: None,
            #[cfg(any(windows, target_os = "linux"))]
            source_journal: None,
        }
    }
    pub(crate) fn with_cooperative_cancel(mut self, cancel: super::sync_exec::CancelToken) -> Self {
        self.cooperative_cancel = Some(cancel);
        self
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn with_source_journal(mut self, journal: Option<Arc<SourceTaskJournal>>) -> Self {
        self.source_journal = journal;
        self
    }
}

impl TransferPlanSnapshot {
    #[cfg(all(test, feature = "fleet-quic", any(windows, target_os = "linux")))]
    pub(super) fn test_fresh(role: super::protocol::Direction, db: Option<PathBuf>) -> Self {
        Self {
            role,
            window_chunks: 4,
            cooperative_cancel: false,
            linux_anonymous_stage: cfg!(target_os = "linux") && db.is_some(),
            retained_checkpoint_bytes: None,
            host_db: db,
            source_task_db: None,
            create_parents_below: None,
            directory_scope: None,
        }
    }

    pub(crate) fn from_plan(plan: &TransferPlan, role: super::protocol::Direction) -> Self {
        Self {
            role,
            window_chunks: plan.window_chunks(),
            cooperative_cancel: plan.cooperative_cancel(),
            linux_anonymous_stage: plan.linux_anonymous_stage(),
            retained_checkpoint_bytes: plan.retained_checkpoint_bytes(),
            #[cfg(any(windows, target_os = "linux"))]
            host_db: plan.host_db().map(|p| p.to_path_buf()),
            #[cfg(any(windows, target_os = "linux"))]
            source_task_db: plan.source_task_db().map(|p| p.to_path_buf()),
            #[cfg(any(windows, target_os = "linux"))]
            create_parents_below: plan.create_parents_below().map(|p| p.to_path_buf()),
            #[cfg(any(windows, target_os = "linux"))]
            directory_scope: None,
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn with_directory_scope(
        mut self,
        scope: Option<Arc<super::directory_scope::DirectoryScopeFence>>,
    ) -> Self {
        self.directory_scope = scope;
        self
    }
}

async fn wait_stop(stop: &mut tokio::sync::watch::Receiver<bool>) {
    if *stop.borrow() {
        return;
    }
    let _ = stop.changed().await;
}

/// Consume this owner's ticket into the real link, then drive the matching pump.
/// `token` is the connection's own device token; it is never logged.
/// SOURCE-only entry used by the local MCP task surface. Same ticket/owner
/// handoff and the same pump; the target path stays with the automatic mode.
pub(crate) async fn run_leased_source(
    runtime: Arc<Runtime>,
    owner: SetupLease,
    token: String,
    plan: TransferPlanSnapshot,
    budget: Duration,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<PeerCommitObservation> {
    ensure!(
        plan.role == super::protocol::Direction::SourceToTarget,
        "MCP task entry only drives source rounds"
    );
    match run_leased_transfer(runtime, owner, token, plan, budget, stop).await? {
        TransferOutcome::SourceObserved(observed) => Ok(*observed),
        TransferOutcome::SourceStoppedRetained(_) => {
            anyhow::bail!("ordinary source entry cannot return peer stop")
        }
        #[cfg(any(windows, target_os = "linux"))]
        TransferOutcome::TargetSettled(_) | TransferOutcome::TargetStoppedRetained { .. } => {
            anyhow::bail!("source entry produced a target outcome")
        }
    }
}

/// Same authenticated source owner; user cancellation is cooperative, while
/// session shutdown remains a hard stop. No peer claim before link admission.
pub(crate) async fn run_leased_source_cooperative(
    runtime: Arc<Runtime>,
    mut owner: SetupLease,
    token: String,
    plan: TransferPlanSnapshot,
    budget: Duration,
    mut stop: tokio::sync::watch::Receiver<bool>,
    cancel: super::sync_exec::CancelToken,
) -> Result<super::relay_io::SourceStopOutcome> {
    ensure!(
        plan.cooperative_cancel && plan.role == super::protocol::Direction::SourceToTarget,
        "source cooperative path requires explicit local plan"
    );
    ensure!(
        !budget.is_zero() && budget <= Duration::from_secs(300),
        "invalid cooperative transfer budget"
    );
    let digest = owner.grant().grant().job_digest;
    let network = runtime.policy.network.clone();
    let link = tokio::select! {biased;
        _=wait_stop(&mut stop)=>anyhow::bail!("session stopped before cooperative link"),
        _=cancel.wait()=>anyhow::bail!("cancelled before cooperative link"),
        result=owner.connect_link(&network,&token,budget)=>result?,
    };
    let window = owner.into_source_window(&runtime, plan.window_chunks)?;
    let outcome = tokio::select! {biased;
        _=wait_stop(&mut stop)=>anyhow::bail!("cooperative source session stopped; peer state unknown"),
        result=super::relay_io::run_source_with_stop(window,link,&cancel)=>result?,
    };
    match &outcome {
        super::relay_io::SourceStopOutcome::Completed(o) => {
            log_completion("peerReportedCompleted", digest, o.receipt())
        }
        super::relay_io::SourceStopOutcome::PeerReportedStoppedRetained(o) => eprintln!(
            "{}",
            serde_json::json!({"event":"fleetTransferStop","version":1,"evidence":"peerReportedStoppedRetained","jobDigest":digest,"bytesReceived":o.bytes_received(),"cleanup":"retained","remoteCleanupConfirmed":false})
        ),
    }
    Ok(outcome)
}

fn log_resume_admission(role: &str, job_digest: [u8; 32], condition_digest: [u8; 32], prefix: u64) {
    eprintln!(
        "{}",
        serde_json::json!({"event":"fleetTransferResumeAdmission","version":1,"role":role,
        "jobDigest":job_digest,"conditionDigest":condition_digest,"verifiedPrefixBytes":prefix})
    );
}
/// Explicit stock restart path. A fresh BOTH-proof owner is consumed once;
/// stopped-owner selection is LOCAL and never supplied by a relay message.
pub(crate) async fn run_resumed_transfer(
    runtime: Arc<Runtime>,
    owner: super::setup_resume::ResumeSetupLease,
    token: String,
    plan: TransferPlanSnapshot,
    recovery: RecoveryPlan,
    budget: Duration,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<TransferOutcome> {
    Box::pin(run_resumed_transfer_inner(
        runtime,
        owner,
        token,
        plan,
        ResumeExecution::new(recovery),
        budget,
        stop,
    ))
    .await
}

/// The same authenticated recovery owner, selected only by the local MCP task.
pub(crate) async fn run_resumed_source(
    runtime: Arc<Runtime>,
    owner: super::setup_resume::ResumeSetupLease,
    token: String,
    plan: TransferPlanSnapshot,
    execution: ResumeExecution,
    budget: Duration,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<PeerCommitObservation> {
    ensure!(
        plan.role == super::protocol::Direction::SourceToTarget,
        "MCP recovery entry only drives source rounds"
    );
    match Box::pin(run_resumed_transfer_inner(
        runtime, owner, token, plan, execution, budget, stop,
    ))
    .await?
    {
        TransferOutcome::SourceObserved(observed) => Ok(*observed),
        TransferOutcome::SourceStoppedRetained(_) => {
            anyhow::bail!("recovery source entry cannot return peer stop")
        }
        #[cfg(any(windows, target_os = "linux"))]
        TransferOutcome::TargetSettled(_) | TransferOutcome::TargetStoppedRetained { .. } => {
            anyhow::bail!("source recovery entry produced target outcome")
        }
    }
}

/// MCP-owned recovery cancellation. The same ResumeSetupLease and source
/// journal are consumed; no stopped owner or grant is reconstructed.
pub(crate) async fn run_resumed_source_cooperative(
    runtime: Arc<Runtime>,
    owner: super::setup_resume::ResumeSetupLease,
    token: String,
    plan: TransferPlanSnapshot,
    execution: ResumeExecution,
    budget: Duration,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<super::relay_io::SourceStopOutcome> {
    ensure!(
        plan.role == super::protocol::Direction::SourceToTarget
            && plan.cooperative_cancel
            && execution.cooperative_cancel.is_some(),
        "recovery cooperative source needs its local task token"
    );
    match Box::pin(run_resumed_transfer_inner(
        runtime, owner, token, plan, execution, budget, stop,
    ))
    .await?
    {
        TransferOutcome::SourceObserved(o) => Ok(super::relay_io::SourceStopOutcome::Completed(*o)),
        TransferOutcome::SourceStoppedRetained(o) => {
            Ok(super::relay_io::SourceStopOutcome::PeerReportedStoppedRetained(*o))
        }
        #[cfg(any(windows, target_os = "linux"))]
        _ => anyhow::bail!("recovery source produced a target outcome"),
    }
}

async fn run_resumed_transfer_inner(
    runtime: Arc<Runtime>,
    mut owner: super::setup_resume::ResumeSetupLease,
    token: String,
    plan: TransferPlanSnapshot,
    execution: ResumeExecution,
    budget: Duration,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<TransferOutcome> {
    let recovery = execution.recovery;
    let cooperative_cancel = execution.cooperative_cancel;
    if plan.role == super::protocol::Direction::SourceToTarget {
        ensure!(
            plan.cooperative_cancel == cooperative_cancel.is_some(),
            "recovery cooperative task owner differs from local plan"
        );
        if let Some(cancel) = &cooperative_cancel {
            ensure!(
                !cancel.is_cancelled(),
                "recovery cancelled before generation admission"
            );
        }
    }
    #[cfg(any(windows, target_os = "linux"))]
    let source_journal = execution.source_journal;
    #[cfg(any(windows, target_os = "linux"))]
    let bound_operation = plan.role == super::protocol::Direction::SourceToTarget
        && recovery.bound_operation(owner.grant())?;
    ensure!(owner.role() == plan.role, "resume transfer role mismatch");
    ensure!(
        !budget.is_zero() && budget <= Duration::from_secs(300),
        "invalid resume transfer budget"
    );
    let job_digest = owner.grant().grant().job_digest;
    let condition_digest = owner
        .condition()
        .context("resume condition missing")?
        .digest();
    let prefix = owner
        .condition()
        .context("resume condition missing")?
        .prefix_bytes();
    #[cfg(any(windows, target_os = "linux"))]
    let source_recovery = if plan.role == super::protocol::Direction::SourceToTarget {
        let journal = match source_journal {
            Some(journal) => Some(journal),
            None => plan
                .source_task_db
                .as_deref()
                .map(SourceTaskJournal::open)
                .transpose()?
                .map(Arc::new),
        };
        ensure!(
            !bound_operation || journal.is_some(),
            "bound recovery operation requires an explicit source task database"
        );
        let input = recovery.source_history_input(owner.grant())?;
        ensure!(
            input.condition_digest == condition_digest && input.checkpoint_bytes == prefix,
            "local recovery selection differs from authenticated owner"
        );
        if let Some(journal) = &journal {
            journal.begin_recovery(&input)?;
        }
        Some((journal, input))
    } else {
        None
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    let source_recovery: Option<()> = None;
    let connecting = owner.connect_link(&runtime.policy.network, &token, budget);
    let connected = if let Some(cancel) = &cooperative_cancel {
        tokio::select! {biased;
            _=wait_stop(&mut stop)=>Err(anyhow::anyhow!("recovery session stopped before link")),
            _=cancel.wait()=>Err(anyhow::anyhow!("recovery cancelled before link")),
            result=connecting=>result,
        }
    } else {
        connecting.await
    };
    let link = match connected {
        Ok(link) => link,
        Err(error) => {
            #[cfg(any(windows, target_os = "linux"))]
            if let Some((journal, input)) = source_recovery.as_ref()
                && let Some(journal) = journal.as_ref()
            {
                let phase = if bound_operation
                    && cooperative_cancel
                        .as_ref()
                        .is_some_and(|cancel| cancel.is_cancelled())
                {
                    SourceRecoveryPhase::CancelledLocally
                } else {
                    SourceRecoveryPhase::Interrupted
                };
                let _ = journal.finish_recovery(input, phase);
            }
            return Err(error);
        }
    };
    let mut none = NoRenewal;
    match plan.role {
        super::protocol::Direction::SourceToTarget => {
            let result:Result<super::relay_io::SourceStopOutcome>=async {
                let window=owner.into_recovery_source_window(&runtime,plan.window_chunks,recovery.max_prefix_bytes)?;
                ensure!(window.bytes_encoded()==0,"recovery must not encode before READY");
                log_resume_admission("source",job_digest,condition_digest,prefix);
                if let Some(cancel)=cooperative_cancel.as_ref() {
                    tokio::select!{biased;
                        _=wait_stop(&mut stop)=>Err(anyhow::anyhow!("resume source session stopped; effects may exist")),
                        result=Box::pin(super::relay_io::run_source_with_stop(window,link,cancel))=>result,
                    }
                }else{
                    tokio::select!{
                        _=wait_stop(&mut stop)=>Err(anyhow::anyhow!("resume source cancelled; effects may exist")),
                        result=Box::pin(run_source_with_renewal(window,link,&mut none))=>result.map(super::relay_io::SourceStopOutcome::Completed),
                    }
                }
            }.await;
            let outcome = match result {
                Ok(outcome) => {
                    #[cfg(any(windows, target_os = "linux"))]
                    if let Some((journal, input)) = source_recovery.as_ref()
                        && let Some(journal) = journal.as_ref()
                    {
                        let phase = match &outcome {
                            super::relay_io::SourceStopOutcome::Completed(_) => {
                                SourceRecoveryPhase::PeerReportedCompleted
                            }
                            super::relay_io::SourceStopOutcome::PeerReportedStoppedRetained(_)
                                if bound_operation =>
                            {
                                SourceRecoveryPhase::PeerReportedStoppedRetained
                            }
                            super::relay_io::SourceStopOutcome::PeerReportedStoppedRetained(_) => {
                                SourceRecoveryPhase::Interrupted
                            }
                        };
                        journal.finish_recovery(input, phase)?;
                    }
                    outcome
                }
                Err(error) => {
                    #[cfg(any(windows, target_os = "linux"))]
                    if let Some((journal, input)) = source_recovery.as_ref()
                        && let Some(journal) = journal.as_ref()
                    {
                        let phase = if bound_operation
                            && cooperative_cancel
                                .as_ref()
                                .is_some_and(|cancel| cancel.is_cancelled())
                        {
                            SourceRecoveryPhase::CancelledLocally
                        } else {
                            SourceRecoveryPhase::Interrupted
                        };
                        let _ = journal.finish_recovery(input, phase);
                    }
                    return Err(error);
                }
            };
            match outcome {
                super::relay_io::SourceStopOutcome::Completed(o) => {
                    log_completion("peerReportedCompleted", job_digest, o.receipt());
                    Ok(TransferOutcome::SourceObserved(Box::new(o)))
                }
                super::relay_io::SourceStopOutcome::PeerReportedStoppedRetained(o) => {
                    eprintln!(
                        "{}",
                        serde_json::json!({"event":"fleetTransferStop","version":1,"evidence":"peerReportedStoppedRetained","jobDigest":job_digest,"bytesReceived":o.bytes_received(),"cleanup":"retained","remoteCleanupConfirmed":false})
                    );
                    Ok(TransferOutcome::SourceStoppedRetained(Box::new(o)))
                }
            }
        }
        #[cfg(any(windows, target_os = "linux"))]
        super::protocol::Direction::TargetToSource => {
            let db = plan
                .host_db
                .as_deref()
                .context("resume target requires local host database")?;
            let host = runtime.open_fleet_host(db, InventoryLimits::default())?;
            host.resume_retained_recovery()?;
            let result = tokio::select! {
                _=wait_stop(&mut stop)=>Err(anyhow::anyhow!("resume target cancelled; effects may exist")),
                result=async {
                    let receiver=owner.into_recovery_receiver(&host,&recovery)?;
                    ensure!(receiver.resumed_prefix()==Some(prefix),"admitted resume prefix differs");
                    log_resume_admission("target",job_digest,condition_digest,prefix);
                    if plan.cooperative_cancel {
                        if let Some(interval)=plan.retained_checkpoint_bytes {
                            Box::pin(super::relay_io::run_target_with_stop_and_checkpoints(receiver,link,interval)).await
                        }else{Box::pin(super::relay_io::run_target_with_stop(receiver,link)).await}
                    }else{
                        let receipt=if let Some(interval)=plan.retained_checkpoint_bytes {
                            Box::pin(run_resumed_target_with_checkpoints(receiver,link,interval)).await?
                        }else{Box::pin(run_target_with_renewal(receiver,link,&mut none)).await?};
                        Ok(super::relay_io::TargetStopOutcome::Completed(receipt))
                    }
                }=>result,
            };
            let closed = host.close();
            let outcome = result?;
            closed.context("resume target host close")?;
            match outcome {
                super::relay_io::TargetStopOutcome::Completed(receipt) => {
                    log_completion("targetSettledLocally", job_digest, &receipt);
                    Ok(TransferOutcome::TargetSettled(receipt))
                }
                super::relay_io::TargetStopOutcome::StoppedLocally { bytes_received } => {
                    eprintln!(
                        "{}",
                        serde_json::json!({"event":"fleetTransferStop","version":1,"evidence":"targetStoppedLocally","jobDigest":job_digest,"bytesReceived":bytes_received,"cleanup":"retained","remoteCleanupConfirmed":false})
                    );
                    Ok(TransferOutcome::TargetStoppedRetained { bytes_received })
                }
            }
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        super::protocol::Direction::TargetToSource => anyhow::bail!("resume target unsupported"),
    }
}

pub(crate) async fn run_leased_transfer(
    runtime: Arc<Runtime>,
    mut owner: SetupLease,
    token: String,
    plan: TransferPlanSnapshot,
    budget: Duration,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<TransferOutcome> {
    ensure!(
        owner.role() == plan.role,
        "transfer plan role differs from leased role"
    );
    ensure!(
        !budget.is_zero() && budget <= Duration::from_secs(300),
        "invalid transfer budget"
    );
    let network = runtime.policy.network.clone();
    let link: FleetLink = owner.connect_link(&network, &token, budget).await?;
    drive_leased_transfer(runtime, owner, link, plan, stop).await
}

#[cfg(feature = "fleet-quic")]
pub(crate) async fn run_direct_transfer(
    runtime: Arc<Runtime>,
    mut owner: SetupLease,
    link: FleetLink,
    plan: TransferPlanSnapshot,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<TransferOutcome> {
    ensure!(
        !*stop.borrow() && owner.role() == plan.role,
        "direct transfer stopped or role mismatch"
    );
    owner.admit_direct_link(&link)?;
    Box::pin(drive_leased_transfer(runtime, owner, link, plan, stop)).await
}

#[cfg(feature = "fleet-quic")]
pub(crate) async fn run_preferred_direct_transfer(
    runtime: Arc<Runtime>,
    owner: super::retirement_vote::PreferredDirect,
    plan: TransferPlanSnapshot,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<TransferOutcome> {
    ensure!(
        !*stop.borrow() && owner.role() == plan.role,
        "preferred direct transfer stopped or role mismatch"
    );
    let (owner, link) = owner.into_transfer()?;
    Box::pin(drive_leased_transfer(runtime, owner, link, plan, stop)).await
}

#[cfg(feature = "fleet-quic")]
pub(crate) async fn run_stock_fallback_transfer(
    runtime: Arc<Runtime>,
    owner: super::retirement_vote::relay_decision::ReadyFallback,
    token: String,
    plan: TransferPlanSnapshot,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<TransferOutcome> {
    ensure!(
        !*stop.borrow() && owner.role() == plan.role,
        "fallback transfer stopped or role mismatch"
    );
    let network = runtime.policy.network.clone();
    let (owner, link) = tokio::select! {
        biased;
        _ = wait_stop(&mut stop) => anyhow::bail!("transfer cancelled before fallback DATA"),
        result = Box::pin(owner.connect(&network, &token)) => result?,
    };
    Box::pin(drive_leased_transfer(runtime, owner, link, plan, stop)).await
}

pub(super) async fn drive_leased_transfer(
    runtime: Arc<Runtime>,
    owner: SetupLease,
    link: FleetLink,
    plan: TransferPlanSnapshot,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<TransferOutcome> {
    let job_digest = owner.grant().grant().job_digest;
    let mut none = NoRenewal;
    #[cfg(any(windows, target_os = "linux"))]
    let mut owner = owner;
    match plan.role {
        super::protocol::Direction::SourceToTarget => {
            let window = owner.into_source_window(&runtime, plan.window_chunks)?;
            let observed = tokio::select! {
                _ = wait_stop(&mut stop) => anyhow::bail!("transfer cancelled before source completion"),
                result = run_source_with_renewal(window, link, &mut none) => result?,
            };
            log_completion("peerReportedCompleted", job_digest, observed.receipt());
            Ok(TransferOutcome::SourceObserved(Box::new(observed)))
        }
        #[cfg(any(windows, target_os = "linux"))]
        super::protocol::Direction::TargetToSource => {
            let db = plan
                .host_db
                .as_deref()
                .context("target transfer needs a local host database")?;
            // Explicit local approval only. Hold the private ancestor guards
            // through receiver admission/publishing; an error leaves directories
            // in place and never changes journal debt.
            #[cfg(any(windows, target_os = "linux"))]
            let _parents = match plan.create_parents_below.as_deref() {
                Some(root) => {
                    let parents = owner.prepare_target_parents(root)?;
                    eprintln!(
                        "target private parent directories created={}",
                        parents.created
                    );
                    Some(parents)
                }
                None => None,
            };
            let host: FleetHost<'_> = match &plan.directory_scope {
                Some(scope) => {
                    runtime.open_directory_host(scope.clone(), InventoryLimits::default())?
                }
                None => runtime.open_fleet_host(db, InventoryLimits::default())?,
            };
            let report = host.inventory()?;
            eprintln!(
                "target host inventory: complete={} usage={:?} entries={} findings={:?}",
                report.complete(),
                report.recorded_usage(),
                report.entries_seen(),
                report.findings()
            );
            host.resume().context("target host resume")?;
            let result = tokio::select! {
                _ = wait_stop(&mut stop) => Err(anyhow::anyhow!("transfer cancelled before target settlement")),
                result = async {
                    #[cfg(windows)]
                    let receiver = {
                        ensure!(!plan.linux_anonymous_stage, "Linux anonymous mode unavailable on Windows");
                        owner.into_receiver(&host)?
                    };
                    #[cfg(target_os = "linux")]
                    let receiver = if plan.linux_anonymous_stage {
                        owner.into_linux_anonymous_receiver(&host)?
                    } else {
                        owner.into_receiver(&host)?
                    };
                    if plan.cooperative_cancel {
                        if let Some(interval)=plan.retained_checkpoint_bytes {
                            Box::pin(super::relay_io::run_target_with_stop_and_checkpoints(receiver,link,interval)).await
                        }else{Box::pin(super::relay_io::run_target_with_stop(receiver,link)).await}
                    } else {
                        let receipt=if let Some(interval)=plan.retained_checkpoint_bytes {
                            Box::pin(super::relay_io::run_resumed_target_with_checkpoints(receiver,link,interval)).await?
                        }else{Box::pin(run_target_with_renewal(receiver,link,&mut none)).await?};
                        Ok(super::relay_io::TargetStopOutcome::Completed(receipt))
                    }
                } => result,
            };
            // The receiver future (and its stage operation) is dropped by the
            // select before this close, so close cannot await this task.
            let closed = host.close();
            let outcome = result?;
            closed.context("target host close after transfer")?;
            match outcome {
                super::relay_io::TargetStopOutcome::Completed(receipt) => {
                    log_completion("targetSettledLocally", job_digest, &receipt);
                    Ok(TransferOutcome::TargetSettled(receipt))
                }
                super::relay_io::TargetStopOutcome::StoppedLocally { bytes_received } => {
                    eprintln!(
                        "{}",
                        serde_json::json!({"event":"fleetTransferStop","version":1,"evidence":"targetStoppedLocally","jobDigest":job_digest,"bytesReceived":bytes_received,"cleanup":"retained","remoteCleanupConfirmed":false})
                    );
                    Ok(TransferOutcome::TargetStoppedRetained { bytes_received })
                }
            }
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        super::protocol::Direction::TargetToSource => {
            anyhow::bail!("target fleet transfer requires Windows host primitives")
        }
    }
}
