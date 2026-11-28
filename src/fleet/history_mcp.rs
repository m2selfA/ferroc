//! Explicit, one-batch query-only MCP action. No network runs on attach/get.
use super::{
    history_query::{HistoryQueryPeer, HistorySource, HistoryTaskSelector},
    setup_config::{RoleFile, SetupProvision},
    source_task_journal::{SourceRemoteHistoryReport, SourceTaskJournal},
};
use crate::{config::Policy, protocol::ToolDefinition, runtime::Runtime, transport};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, Weak},
    task::{Context as TaskContext, Poll},
};
use tokio::{sync::watch, task::JoinHandle};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    Ready,
    Running,
    StopRequested,
    CompletedLocalQuery,
    CancelledLocally,
    Failed,
}
struct State {
    phase: Phase,
    closed: bool,
    active: bool,
    worker: Option<JoinHandle<()>>,
}
pub(crate) struct HistoryMcp {
    runtime: Weak<Runtime>,
    provision: Arc<SetupProvision>,
    credentials: Arc<transport::Credentials>,
    state: Arc<Mutex<State>>,
    stop: watch::Sender<bool>,
    changed: watch::Sender<u64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    operation: Operation,
    request_id: Uuid,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operation {
    Start,
    Get,
    Cancel,
}

// Drop native work/captured credentials before publishing the drain event,
// including an unpolled future or panic. Never retain an untracked worker.
struct Exit {
    state: Arc<Mutex<State>>,
    changed: watch::Sender<u64>,
}
impl Drop for Exit {
    fn drop(&mut self) {
        let mut s = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(s.phase, Phase::Running | Phase::StopRequested) {
            s.phase = Phase::Failed;
        }
        s.active = false;
        self.changed.send_modify(|n| *n += 1);
    }
}
struct Work {
    future: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
    exit: Option<Exit>,
}
impl Future for Work {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        match self
            .future
            .as_mut()
            .expect("history work")
            .as_mut()
            .poll(cx)
        {
            Poll::Pending => Poll::Pending,
            Poll::Ready(()) => {
                self.future.take();
                self.exit.take();
                Poll::Ready(())
            }
        }
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        self.future.take();
        self.exit.take();
    }
}

impl HistoryMcp {
    pub(crate) fn open(
        runtime: &Arc<Runtime>,
        provision: Arc<SetupProvision>,
        credentials: Arc<transport::Credentials>,
    ) -> Result<Arc<Self>> {
        ensure!(
            provision.mcp_history_requested(),
            "history MCP is not enabled locally"
        );
        provision.validate_route_origin(&credentials.relay_url)?;
        let (_, role, _, _, local) = provision
            .history_round()?
            .context("history round missing")?;
        ensure!(
            role == RoleFile::Source
                && local.job.source_device
                    == super::protocol::device_digest(&credentials.device_id)?,
            "history MCP requires this source identity"
        );
        ensure!(
            provision.history_retry_plan().is_some() && provision.history_consumption_proof(),
            "history MCP requires explicit bounded v2 retry plan"
        );
        let (stop, _) = watch::channel(false);
        let (changed, _) = watch::channel(0);
        Ok(Arc::new(Self {
            runtime: Arc::downgrade(runtime),
            provision,
            credentials,
            state: Arc::new(Mutex::new(State {
                phase: Phase::Ready,
                closed: false,
                active: false,
                worker: None,
            })),
            stop,
            changed,
        }))
    }
    fn check_request(&self, id: Uuid) -> Result<()> {
        let (_, _, selected, _, _) = self
            .provision
            .history_round()?
            .context("history round missing")?;
        ensure!(
            !id.is_nil() && id == selected,
            "request is not the locally configured history batch"
        );
        Ok(())
    }
    fn start(&self) -> Result<()> {
        tokio::runtime::Handle::try_current().context("history MCP needs an async host")?;
        let runtime = self.runtime.upgrade().context("history MCP Runtime gone")?;
        let _cut = runtime.fleet_history_guard()?;
        let mut s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history MCP state poisoned"))?;
        ensure!(!s.closed, "history MCP stopped");
        if s.phase != Phase::Ready {
            return Ok(());
        }
        let policy = runtime.policy.clone();
        let provision = self.provision.clone();
        let credentials = self.credentials.clone();
        let state = self.state.clone();
        let stop = self.stop.subscribe();
        let cancelled = stop.clone();
        let future = Box::pin(async move {
            let result = run(policy, provision, credentials, stop).await;
            let mut s = state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            s.phase = if result.is_ok() {
                Phase::CompletedLocalQuery
            } else if *cancelled.borrow() {
                Phase::CancelledLocally
            } else {
                Phase::Failed
            };
        });
        let exit = Exit {
            state: self.state.clone(),
            changed: self.changed.clone(),
        };
        s.phase = Phase::Running;
        s.active = true;
        s.worker = Some(tokio::spawn(Work {
            future: Some(future),
            exit: Some(exit),
        }));
        Ok(())
    }
    fn cancel(&self) -> Result<()> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history MCP state poisoned"))?;
        match s.phase {
            Phase::Ready => s.phase = Phase::CancelledLocally,
            Phase::Running => {
                s.phase = Phase::StopRequested;
                let _ = self.stop.send(true);
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) fn stop_admission(&self) -> Result<()> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history MCP state poisoned"))?;
        s.closed = true;
        if s.phase == Phase::Ready {
            s.phase = Phase::CancelledLocally;
        }
        if s.active {
            if s.phase == Phase::Running {
                s.phase = Phase::StopRequested;
            }
            let _ = self.stop.send(true);
        }
        Ok(())
    }
    pub(crate) async fn drain(&self) -> Result<()> {
        let mut changed = self.changed.subscribe();
        loop {
            if !self
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("history MCP state poisoned"))?
                .active
            {
                return Ok(());
            }
            changed
                .changed()
                .await
                .context("history MCP drain observer closed")?;
        }
    }
    fn snapshot(&self, id: Uuid) -> Result<Value> {
        let (phase, closed, active) = {
            let s = self
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("history MCP state poisoned"))?;
            (s.phase, s.closed, s.active)
        };
        let mut reports: Vec<SourceRemoteHistoryReport> = Vec::new();
        if !active {
            let (_, _, _, path, local) = self
                .provision
                .history_round()?
                .context("history round missing")?;
            let plan = self
                .provision
                .history_retry_plan()
                .context("history retry plan missing")?;
            reports =
                super::source_task_journal::read_existing_remote_reports(&path, plan.request_ids())
                    .map_err(|_| {
                        anyhow::anyhow!("configured source history reports unavailable")
                    })?;
            for report in &reports {
                ensure!(
                    report.job_digest == local.job.digest()?
                        && report.transfer_id == local.job.transfer_id
                        && report.file_id == local.job.file_id,
                    "history report differs from local job"
                );
            }
        }
        Ok(
            json!({"requestId":id,"phase":phase,"closed":closed,"queryActive":active,"observationScope":"sourceRemoteHistory","reports":reports,"reportsReadDeferred":active,"remoteAckDelivery":"unknown","cancellationScope":"localQueryOnly"}),
        )
    }
    pub(crate) async fn call(self: &Arc<Self>, args: Value) -> Result<Value> {
        let request: Request =
            serde_json::from_value(args).context("invalid explicit reconciliation request")?;
        self.check_request(request.request_id)?;
        match request.operation {
            Operation::Start => self.start()?,
            Operation::Get => {}
            Operation::Cancel => self.cancel()?,
        }
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.snapshot(request.request_id)).await?
    }
}
impl Drop for HistoryMcp {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}
async fn run(
    policy: Policy,
    provision: Arc<SetupProvision>,
    credentials: Arc<transport::Credentials>,
    stop: watch::Receiver<bool>,
) -> Result<()> {
    let plan = provision
        .history_retry_plan()
        .context("history retry plan missing")?;
    let ids = plan.request_ids().to_vec();
    let budget = plan.budget();
    transport::run_history_v2_with_retry_until(
        &policy,
        &credentials,
        &ids,
        budget,
        move |runtime, _id| {
            let provision = provision.clone();
            async move {
                let (_, role, _, database, local) = provision
                    .history_round()?
                    .context("history round missing")?;
                ensure!(role == RoleFile::Source, "history MCP source role changed");
                let peer = HistoryQueryPeer {
                    device: local.peer.device,
                    fingerprint: local.peer.fingerprint,
                    slot: local.peer.slot,
                };
                let scope = runtime.open_fleet_history_queries(local.identity, peer)?;
                let job = local.job;
                let approval = scope.approve_source(
                    job.clone(),
                    HistoryTaskSelector::Job {
                        transfer_id: job.transfer_id,
                        file_id: job.file_id,
                    },
                    HistorySource::Existing(&database),
                )?;
                let journal = Arc::new(SourceTaskJournal::open(&database)?);
                Ok(transport::HistoryRetryApproval::Source {
                    scope,
                    approval,
                    journal,
                })
            }
        },
        stop,
    )
    .await
}
pub(crate) fn tool_definition() -> ToolDefinition {
    ToolDefinition { name: "transfer_reconcile".into(), description: "Explicit query-only operation for one locally configured source history batch. start runs the approved bounded v2 plan; get reads only local reports; cancel requests local stop. Historical results never prove original DATA ACK delivery, current target bytes or cleanup.".into(), input_schema: json!({"type":"object","additionalProperties":false,"properties":{"operation":{"type":"string","enum":["start","get","cancel"]},"requestId":{"type":"string","format":"uuid"}},"required":["operation","requestId"]}) }
}
#[cfg(test)]
#[path = "history_mcp_tests.rs"]
mod tests;
