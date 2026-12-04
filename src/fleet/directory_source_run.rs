//! Source-only native sequencing on the SAME MCP table/session. Existing task,
//! route and setup capacities are never widened/cleared. This is not a remote
//! approval endpoint or a full directory scope-rotation implementation.
use super::*;
use crate::fleet::{
    mcp_transfer::McpTransfer,
    sync_run::{RetryDisposition, RunLedger, RunStatus},
};
use std::time::Duration;
/// Keeps global order and authenticated source-observed receipts. Each target
/// must independently approve the exact next job; each relay route must also
/// be explicitly approved. Caller must wait for actual target readiness before
/// supplying a new grant. This object does not infer peer drain from an ACK.
pub struct DirectorySourceRun {
    endpoint: DirectoryEndpoint,
    ledger: RunLedger,
}
struct Pending<'a> {
    endpoint: &'a mut DirectoryEndpoint,
    service: Arc<McpTransfer>,
    task: Option<Uuid>,
    finished: bool,
}
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.endpoint.abort_selected();
            if let Some(id) = self.task {
                let _ = self.service.cancel(id);
            }
        }
    }
}
impl Drop for DirectorySourceRun {
    fn drop(&mut self) {
        self.endpoint.abort_selected();
    }
}
impl DirectorySourceRun {
    pub fn new(mut endpoint: DirectoryEndpoint) -> Result<Self> {
        ensure!(
            endpoint.root.role == Direction::SourceToTarget
                && endpoint.next == 0
                && !endpoint.faulted,
            "source directory run needs unused source endpoint"
        );
        let rt = endpoint
            .root
            .runtime
            .upgrade()
            .context("directory Runtime gone")?;
        let service = rt
            .fleet_mcp()?
            .context("directory source needs local MCP session")?;
        endpoint.task_scope = Some(
            service
                .task_table()
                .open_directory(&endpoint.root.plan_id, &endpoint.plan)?,
        );
        let ledger = RunLedger::new(&endpoint.plan);
        Ok(Self { endpoint, ledger })
    }
    pub(crate) fn ensure_runtime(&self, runtime: &Arc<Runtime>) -> Result<()> {
        self.endpoint.ensure_runtime(runtime)
    }
    pub fn plan(&self) -> &SyncPlan {
        &self.endpoint.plan
    }
    pub fn ledger(&self) -> &RunLedger {
        &self.ledger
    }
    pub(crate) fn reject_next(&mut self, reason: &str) -> Result<RunStatus> {
        let disposition = if self.ledger.active_path().is_some() {
            RetryDisposition::ReconcileBeforeResend
        } else {
            RetryDisposition::FreshApproval
        };
        self.endpoint.abort_selected();
        if self.ledger.active_path().is_some() {
            self.ledger.fail_with(disposition, reason)?;
        } else if self.ledger.driver_next_index()?.is_some() {
            self.ledger.start_next()?;
            self.ledger.fail_with(disposition, reason)?;
        }
        Ok(self.ledger.status())
    }
    pub(crate) fn cancel(&mut self) -> Result<RunStatus> {
        self.endpoint.abort_selected();
        self.ledger
            .cancel("directory source cancelled; target state may be unknown")?;
        Ok(self.ledger.status())
    }

    /// Uses only this Runtime's authenticated wait_current_outcome result.
    /// No external receipt parameter, no target private IO/cleanup guarantee.
    /// On dropped future, local task is cancelled and this ledger remains in-flight
    /// and non-resumable; no successor is admitted. Completed items are retained.
    pub async fn run_next(
        &mut self,
        id: Uuid,
        grant: ValidatedGrant,
        clock: ApprovedLocalClock,
        budget: Duration,
        cancel: &CancelToken,
    ) -> Result<RunStatus> {
        ensure!(
            !budget.is_zero() && budget <= Duration::from_secs(300),
            "directory task budget outside1..300s"
        );
        self.ledger.validate_plan(&self.endpoint.plan)?;
        let Some(index) = self.ledger.driver_next_index()? else {
            return Ok(self.ledger.status());
        };
        ensure!(
            index == self.endpoint.next,
            "directory source index changed"
        );
        if cancel.is_cancelled() {
            self.endpoint.abort_selected();
            self.ledger
                .cancel("directory cancelled before next local approval")?;
            return Ok(self.ledger.status());
        }
        let rt = self
            .endpoint
            .root
            .runtime
            .upgrade()
            .context("directory Runtime gone")?;
        let service = rt.fleet_mcp()?.context("directory MCP session gone")?;
        self.ledger.start_next()?;
        let deadline = tokio::time::Instant::now() + budget;
        let mut local_activation_started = false;
        let result:Result<_>=async {
   let mut pending=Pending{endpoint:&mut self.endpoint,service:service.clone(),task:None,finished:false};
   local_activation_started = true;
   let admission=pending.endpoint.admit_next(id,grant,clock)?;
   tokio::select!{biased;_=cancel.wait()=>anyhow::bail!("directory cancelled during local activation"),result=tokio::time::timeout_at(deadline,admission.wait())=>{result.context("directory activation deadline")??;}}
   let remaining=deadline.saturating_duration_since(tokio::time::Instant::now());
   ensure!(!remaining.is_zero(),"directory deadline before source start");
   let task=service.send_file(id,remaining)?;pending.task=Some(task);
   let observation=tokio::select!{biased;_=cancel.wait()=>anyhow::bail!("directory cancelled during source task"),result=tokio::time::timeout_at(deadline,service.wait_current_outcome(task))=>result.context("directory source deadline")??};
   let observation=match observation {crate::fleet::transport_driver::TransferOutcome::SourceObserved(value)=>*value,_=>anyhow::bail!("directory source task stopped without authenticated completion")};
   pending.finished=true;Ok(observation)
  }.await;
        match result {
            Ok(observation) => {
                if let Err(e) = self.ledger.settle(observation.receipt()) {
                    self.endpoint.abort_selected();
                    self.ledger.fail_with(
                        RetryDisposition::ReconcileBeforeResend,
                        &format!("directory source receipt: {e:#}"),
                    )?;
                }
            }
            Err(e) => {
                if cancel.is_cancelled() {
                    self.ledger
                        .cancel("directory source cancellation; target state may be unknown")?;
                } else {
                    let disposition = if local_activation_started {
                        RetryDisposition::ReconcileBeforeResend
                    } else {
                        RetryDisposition::FreshApproval
                    };
                    self.ledger
                        .fail_with(disposition, &format!("directory source task: {e:#}"))?;
                }
            }
        }
        Ok(self.ledger.status())
    }
}
