//! Explicit native per-connection query adapter. No socket/relay route or MCP
//! tool. Local approval is never derived from an incoming frame. A trusted
//! caller must supply its actual connection scope/authenticated sender and
//! report successful writes only after its original transport write completes.
use super::{
    history_query::{
        HISTORY_QUERY_ACCEPTANCE_VERSION, HISTORY_QUERY_VERSION, HistoryChallenge, HistoryConfirm,
        HistoryConsumptionProof, HistoryOffer, HistoryQueryApproval, HistoryQueryObservation,
        HistoryQueryScope, HistoryResult, HistoryWriteGuard, MAX_HISTORY_QUERY_ACTIVE,
        MAX_HISTORY_QUERY_HISTORY, MAX_HISTORY_QUERY_MESSAGE,
    },
    protocol::Direction,
    sync_exec::CancelToken,
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc, oneshot};
use uuid::Uuid;
const INBOX: usize = 2;
const OUTBOX: usize = 8;
const WRITE_BUDGET: Duration = Duration::from_secs(5);
const MAX_ENVELOPE: usize = 2 * MAX_HISTORY_QUERY_MESSAGE + 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Stage {
    Offer,
    Challenge,
    Confirm,
    Result,
    Accepted,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope {
    version: u16,
    id: Uuid,
    stage: Stage,
    payload: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryBackendPhase {
    Queued,
    Running,
    CancelRequested,
    Finished,
    Interrupted,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryBackendFailure {
    Cancelled,
    LocalStop,
    Deadline,
    Protocol,
    WriteUnavailable,
    WorkerFailed,
    WorkerDropped,
    ObserverDropped,
}
/// Query completion only. TargetReplyWritten is a local transport claim; it
/// proves neither source acceptance nor settlement. Neither outcome is a DATA
/// CommitAck, task completion or persisted source-history mutation.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum HistoryBackendOutcome {
    SourceObservation(Box<HistoryQueryObservation>),
    TargetReplyWritten,
    /// The target verified a source signature bound to this query result. This is
    /// not a DATA CommitAck or proof of original transfer completion.
    TargetVerifiedSourceAcceptance,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryBackendSnapshot {
    pub id: Uuid,
    pub scope: Uuid,
    pub phase: HistoryBackendPhase,
    pub failure: Option<HistoryBackendFailure>,
    pub blocking: usize,
    pub pending_writes: usize,
}
struct Entry {
    next: Option<Stage>,
    version: u16,
    until: Instant,
    cancel: CancelToken,
    terminal: bool,
    worker_done: bool,
    blocking: usize,
    writes: usize,
    phase: HistoryBackendPhase,
    cause: Option<HistoryBackendFailure>,
    result: Option<Result<HistoryBackendOutcome>>,
    completion: Option<oneshot::Sender<Result<HistoryBackendOutcome>>>,
    inbound: mpsc::Sender<Envelope>,
    #[cfg(test)]
    error: Option<String>,
}
struct State {
    closed: bool,
    protocol_version: Option<u16>,
    entries: BTreeMap<Uuid, Entry>,
    outbox: VecDeque<HistoryEmission>,
}
pub(crate) struct HistoryBackendControl {
    runtime: Weak<Runtime>,
    scope: HistoryQueryScope,
    local_device: String,
    peer: String,
    state: Mutex<State>,
    out_ready: Notify,
    drained: Notify,
    write_budget: Duration,
}
#[derive(Clone)]
pub struct HistoryQueryBackend {
    inner: Arc<HistoryBackendControl>,
}
pub struct HistoryQueryOutbox {
    inner: Arc<HistoryBackendControl>,
}
impl Drop for HistoryQueryOutbox {
    fn drop(&mut self) {
        let _ = self.inner.stop_admission();
    }
}
impl HistoryQueryOutbox {
    pub fn scope(&self) -> Uuid {
        self.inner.scope.scope()
    }
    pub fn peer_device(&self) -> &str {
        &self.inner.peer
    }
    pub async fn recv(&mut self) -> Option<HistoryEmission> {
        loop {
            let wait = self.inner.out_ready.notified();
            tokio::pin!(wait);
            wait.as_mut().enable();
            {
                let mut s = self.inner.state.lock().ok()?;
                if let Some(mut item) = s.outbox.pop_front() {
                    // The queue keeps only a weak link to avoid a backend cycle.
                    // Once a writer receives the item, its handoff owns the backend
                    // until the writer reports or drops the emission.
                    item.keepalive = Some(self.inner.clone());
                    return Some(item);
                }
                if s.closed {
                    return None;
                }
            }
            wait.await;
        }
    }
}
/// Non-cloneable live writer handoff. `prepare_frame` rechecks current trust on
/// a tracked blocking lane. The caller owns this item until send completes or
/// is cancelled; `report_written` may be called only after successful send.
/// Holding an item after stop keeps shutdown/drain pending until it is dropped.
pub struct HistoryEmission {
    inner: Weak<HistoryBackendControl>,
    keepalive: Option<Arc<HistoryBackendControl>>,
    id: Uuid,
    frame: Vec<u8>,
    guard: Arc<HistoryWriteGuard>,
    until: Instant,
    prepared: bool,
    written: Option<oneshot::Sender<()>>,
    counted: bool,
}
impl HistoryEmission {
    pub fn peer_device(&self) -> Result<String> {
        Ok(self
            .inner
            .upgrade()
            .context("history writer backend gone")?
            .peer
            .clone())
    }
    pub async fn prepare_frame(&mut self) -> Result<Vec<u8>> {
        let inner = self
            .inner
            .upgrade()
            .context("history writer backend gone")?;
        inner.check_live(self.id)?;
        ensure!(Instant::now() < self.until, "history write deadline");
        let guard = self.guard.clone();
        let frame = self.frame.clone();
        let bytes = blocking_step(inner.clone(), self.id, (guard, frame), |(guard, frame)| {
            guard.check()?;
            Ok(frame)
        })
        .await?;
        inner.check_live(self.id)?;
        ensure!(Instant::now() < self.until, "history write deadline");
        self.prepared = true;
        Ok(bytes)
    }
    pub fn report_written(mut self) -> Result<()> {
        let inner = self
            .inner
            .upgrade()
            .context("history writer backend gone")?;
        inner.check_live(self.id)?;
        ensure!(
            self.prepared && Instant::now() < self.until,
            "history write not prepared or expired"
        );
        self.written
            .take()
            .context("history write already reported")?
            .send(())
            .map_err(|_| anyhow::anyhow!("history write observer gone"))?;
        Ok(())
    }
}
impl Drop for HistoryEmission {
    fn drop(&mut self) {
        drop(self.written.take());
        if self.counted {
            if let Some(inner) = self.inner.upgrade() {
                inner.release_write(self.id);
            }
            self.counted = false;
        }
    }
}
impl HistoryQueryBackend {
    pub(crate) fn create(
        runtime: &Arc<Runtime>,
        scope: HistoryQueryScope,
    ) -> Result<(Self, HistoryQueryOutbox)> {
        let (local_device, peer) = scope.backend_binding(runtime)?;
        let inner = Arc::new(HistoryBackendControl {
            runtime: Arc::downgrade(runtime),
            scope,
            local_device,
            peer,
            state: Mutex::new(State {
                closed: false,
                protocol_version: None,
                entries: BTreeMap::new(),
                outbox: VecDeque::new(),
            }),
            out_ready: Notify::new(),
            drained: Notify::new(),
            write_budget: WRITE_BUDGET,
        });
        Ok((
            Self {
                inner: inner.clone(),
            },
            HistoryQueryOutbox { inner },
        ))
    }
    pub(crate) fn control(&self) -> Weak<HistoryBackendControl> {
        Arc::downgrade(&self.inner)
    }
    pub fn scope(&self) -> Uuid {
        self.inner.scope.scope()
    }
    pub fn local_device(&self) -> &str {
        &self.inner.local_device
    }
    pub fn peer_device(&self) -> &str {
        &self.inner.peer
    }
    /// Explicit native approval factories only; this reference is not exposed on
    /// any wire/MCP surface. Synchronous source/DB preparation needs a blocking
    /// lane when used by an async caller, just like the original scope API.
    pub fn local_scope(&self) -> &HistoryQueryScope {
        &self.inner.scope
    }
    pub fn start_source(
        &self,
        id: Uuid,
        approval: HistoryQueryApproval,
    ) -> Result<oneshot::Receiver<Result<HistoryBackendOutcome>>> {
        self.start(
            id,
            approval,
            Direction::SourceToTarget,
            HISTORY_QUERY_VERSION,
        )
    }
    pub fn start_source_with_consumption(
        &self,
        id: Uuid,
        approval: HistoryQueryApproval,
    ) -> Result<oneshot::Receiver<Result<HistoryBackendOutcome>>> {
        self.start(
            id,
            approval,
            Direction::SourceToTarget,
            HISTORY_QUERY_ACCEPTANCE_VERSION,
        )
    }
    pub fn arm_target(
        &self,
        id: Uuid,
        approval: HistoryQueryApproval,
    ) -> Result<oneshot::Receiver<Result<HistoryBackendOutcome>>> {
        self.start(
            id,
            approval,
            Direction::TargetToSource,
            HISTORY_QUERY_VERSION,
        )
    }
    pub fn arm_target_with_consumption(
        &self,
        id: Uuid,
        approval: HistoryQueryApproval,
    ) -> Result<oneshot::Receiver<Result<HistoryBackendOutcome>>> {
        self.start(
            id,
            approval,
            Direction::TargetToSource,
            HISTORY_QUERY_ACCEPTANCE_VERSION,
        )
    }
    pub fn protocol_version(&self) -> Result<Option<u16>> {
        Ok(self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?
            .protocol_version)
    }
    fn start(
        &self,
        id: Uuid,
        approval: HistoryQueryApproval,
        role: Direction,
        version: u16,
    ) -> Result<oneshot::Receiver<Result<HistoryBackendOutcome>>> {
        ensure!(!id.is_nil(), "nil history adapter round");
        let handle =
            tokio::runtime::Handle::try_current().context("history backend needs Tokio runtime")?;
        let runtime = self
            .inner
            .runtime
            .upgrade()
            .context("history Runtime gone")?;
        let _cut = runtime.fleet_history_guard()?;
        let (until, _digest) = approval.backend_admission(&self.inner.scope, role)?;
        let (cancel, rx, result_rx) = {
            let mut s = self
                .inner
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
            ensure!(
                !s.closed
                    && s.entries.len() < MAX_HISTORY_QUERY_HISTORY
                    && s.entries.values().filter(|e| !e.terminal).count()
                        < MAX_HISTORY_QUERY_ACTIVE,
                "history backend closed/full"
            );
            ensure!(!s.entries.contains_key(&id), "history adapter round spent");
            ensure!(
                Instant::now() < until,
                "history approval expired before activation"
            );
            ensure!(
                s.protocol_version.is_none_or(|current| current == version),
                "history backend cannot mix protocol versions"
            );
            s.protocol_version.get_or_insert(version);
            let (cancel, (tx, rx), (result_tx, result_rx)) =
                (CancelToken::new(), mpsc::channel(INBOX), oneshot::channel());
            s.entries.insert(
                id,
                Entry {
                    next: Some(if role == Direction::SourceToTarget {
                        Stage::Challenge
                    } else {
                        Stage::Offer
                    }),
                    version,
                    until,
                    cancel: cancel.clone(),
                    terminal: false,
                    worker_done: false,
                    blocking: 0,
                    writes: 0,
                    phase: HistoryBackendPhase::Queued,
                    cause: None,
                    result: None,
                    completion: Some(result_tx),
                    inbound: tx,
                    #[cfg(test)]
                    error: None,
                },
            );
            (cancel, rx, result_rx)
        };
        let inner = self.inner.clone();
        let drive = Box::pin(async move {
            tokio::select! {biased;_=cancel.wait()=>Err(anyhow::anyhow!("history query cancelled")),_=tokio::time::sleep_until(until.into())=>{inner.fail(id,HistoryBackendFailure::Deadline);Err(anyhow::anyhow!("history query deadline"))},result=drive_round(inner.clone(),id,role,version,approval,rx,cancel.clone())=>result}
        });
        let owner = OwnedRound {
            future: Some(drive),
            completion: WorkerCompletion {
                inner: self.inner.clone(),
                id,
                done: false,
            },
        };
        handle.spawn(owner.run());
        Ok(result_rx)
    }
    /// The adapter supplies its actual scope and authenticated sender separately;
    /// neither value is accepted from JSON. This method does not authenticate a
    /// socket; it remains a trusted native transport boundary.
    pub fn receive(
        &self,
        connection_scope: Uuid,
        authenticated_sender: &str,
        raw: &[u8],
    ) -> Result<()> {
        ensure!(
            connection_scope == self.scope() && authenticated_sender == self.inner.peer,
            "foreign history connection/sender"
        );
        ensure!(
            !raw.is_empty() && raw.len() <= MAX_ENVELOPE,
            "history envelope too large"
        );
        let frame: Envelope = serde_json::from_slice(raw)?;
        ensure!(
            matches!(
                frame.version,
                HISTORY_QUERY_VERSION | HISTORY_QUERY_ACCEPTANCE_VERSION
            ) && !frame.id.is_nil()
                && !frame.payload.is_empty()
                && frame.payload.len() <= MAX_HISTORY_QUERY_MESSAGE,
            "invalid history envelope"
        );
        let mut s = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
        ensure!(!s.closed, "history backend stopped");
        let e = s
            .entries
            .get_mut(&frame.id)
            .context("history round not locally armed")?;
        ensure!(
            !e.terminal && !e.worker_done && !e.cancel.is_cancelled(),
            "history round not receiving"
        );
        if Instant::now() >= e.until || e.version != frame.version || e.next != Some(frame.stage) {
            e.cause.get_or_insert(HistoryBackendFailure::Protocol);
            e.phase = HistoryBackendPhase::CancelRequested;
            e.cancel.cancel();
            anyhow::bail!("history phase/deadline rejected")
        }
        e.next = match frame.stage {
            Stage::Offer => Some(Stage::Confirm),
            Stage::Challenge => Some(Stage::Result),
            Stage::Confirm if e.version == HISTORY_QUERY_ACCEPTANCE_VERSION => {
                Some(Stage::Accepted)
            }
            _ => None,
        };
        if e.inbound.try_send(frame).is_err() {
            e.cause.get_or_insert(HistoryBackendFailure::Protocol);
            e.phase = HistoryBackendPhase::CancelRequested;
            e.cancel.cancel();
            anyhow::bail!("history inbox unavailable")
        }
        Ok(())
    }
    pub fn snapshot(&self, id: Uuid) -> Result<HistoryBackendSnapshot> {
        let s = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
        let e = s.entries.get(&id).context("unknown history query")?;
        Ok(HistoryBackendSnapshot {
            id,
            scope: self.scope(),
            phase: e.phase,
            failure: e.cause,
            blocking: e.blocking,
            pending_writes: e.writes,
        })
    }
    pub fn request_cancel(&self, id: Uuid) -> Result<bool> {
        let mut s = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
        let e = s.entries.get_mut(&id).context("unknown history query")?;
        if e.terminal || e.cause.is_some() {
            return Ok(false);
        }
        e.cause = Some(HistoryBackendFailure::Cancelled);
        e.phase = HistoryBackendPhase::CancelRequested;
        e.cancel.cancel();
        Ok(true)
    }
    pub async fn shutdown(&self) -> Result<()> {
        self.inner.stop_admission()?;
        self.inner.drain().await
    }
}
impl HistoryBackendControl {
    fn check_live(&self, id: Uuid) -> Result<()> {
        let s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
        let e = s.entries.get(&id).context("history entry missing")?;
        ensure!(
            !s.closed
                && !e.terminal
                && !e.worker_done
                && !e.cancel.is_cancelled()
                && Instant::now() < e.until,
            "history query retired/expired"
        );
        Ok(())
    }
    fn fail(&self, id: Uuid, reason: HistoryBackendFailure) {
        if let Ok(mut s) = self.state.lock()
            && let Some(e) = s.entries.get_mut(&id)
            && !e.terminal
        {
            e.cause.get_or_insert(reason);
            e.phase = HistoryBackendPhase::CancelRequested;
            e.cancel.cancel();
        }
    }
    pub(crate) fn retired(&self) -> Result<bool> {
        let s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
        Ok(s.closed && s.outbox.is_empty() && s.entries.values().all(|e| e.terminal))
    }
    pub(crate) fn stop_admission(&self) -> Result<()> {
        let queued = {
            let mut s = self
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
            s.closed = true;
            for e in s.entries.values_mut() {
                if !e.terminal {
                    e.cause.get_or_insert(HistoryBackendFailure::LocalStop);
                    e.phase = HistoryBackendPhase::CancelRequested;
                    e.cancel.cancel();
                }
            }
            std::mem::take(&mut s.outbox)
        };
        self.scope
            .control()
            .upgrade()
            .context("history crypto scope gone")?
            .stop_admission()?;
        drop(queued);
        self.out_ready.notify_waiters();
        self.drained.notify_waiters();
        Ok(())
    }
    pub(crate) async fn drain(&self) -> Result<()> {
        loop {
            let wait = self.drained.notified();
            tokio::pin!(wait);
            wait.as_mut().enable();
            {
                let s = self
                    .state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
                if s.outbox.is_empty() && s.entries.values().all(|e| e.terminal) {
                    return Ok(());
                }
            }
            wait.await;
        }
    }
    fn settle_ready(&self, id: Uuid) {
        let completion = {
            let mut s = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(e) = s.entries.get_mut(&id) else {
                return;
            };
            if e.terminal || !e.worker_done || e.blocking != 0 || e.writes != 0 {
                return;
            }
            e.terminal = true;
            if e.cause.is_none() && Instant::now() >= e.until {
                e.cause = Some(HistoryBackendFailure::Deadline)
            }
            let result = if e.cause.is_some() {
                Err(anyhow::anyhow!("history query interrupted or failed"))
            } else {
                e.result
                    .take()
                    .unwrap_or_else(|| Err(anyhow::anyhow!("history query result absent")))
            };
            if e.cause.is_none() && result.is_err() {
                e.cause = Some(HistoryBackendFailure::WorkerFailed)
            }
            e.phase = match e.cause {
                None => HistoryBackendPhase::Finished,
                Some(
                    HistoryBackendFailure::Cancelled
                    | HistoryBackendFailure::LocalStop
                    | HistoryBackendFailure::ObserverDropped,
                ) => HistoryBackendPhase::Interrupted,
                Some(_) => HistoryBackendPhase::Failed,
            };
            drop(e.result.take());
            e.completion.take().map(|tx| (tx, result))
        };
        if let Some((tx, result)) = completion
            && tx.send(result).is_err()
        {
            let mut s = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(e) = s.entries.get_mut(&id) {
                e.cause
                    .get_or_insert(HistoryBackendFailure::ObserverDropped);
                e.phase = HistoryBackendPhase::Interrupted;
            }
        }
        self.drained.notify_waiters();
    }
    fn worker_done(
        &self,
        id: Uuid,
        result: Result<HistoryBackendOutcome>,
        forced: Option<HistoryBackendFailure>,
    ) {
        {
            let mut s = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let e = s.entries.get_mut(&id).expect("owned history worker");
            #[cfg(test)]
            if let Err(error) = &result {
                e.error = Some(format!("{error:#}"));
            }
            if let Some(f) = forced {
                e.cause.get_or_insert(f);
            }
            if result.is_err() {
                e.cause.get_or_insert(HistoryBackendFailure::WorkerFailed);
            }
            e.worker_done = true;
            e.result = Some(result);
        }
        let queued = {
            let mut s = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (queued, retained): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut s.outbox)
                .into_iter()
                .partition(|item| item.id == id);
            s.outbox = retained;
            queued
        };
        // Only frames not handed to a writer remain in this queue. Drop them
        // OUTSIDE the state lock: their write guards release through this table.
        // A held writer or detached blocking operation must finish independently.
        drop(queued);
        self.settle_ready(id);
    }
    fn release_write(&self, id: Uuid) {
        {
            let mut s = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let e = s.entries.get_mut(&id).expect("owned history write");
            e.writes = e.writes.checked_sub(1).expect("history write balance");
        }
        self.settle_ready(id);
    }
    fn release_block(&self, id: Uuid) {
        {
            let mut s = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let e = s
                .entries
                .get_mut(&id)
                .expect("owned history blocking operation");
            e.blocking = e.blocking.checked_sub(1).expect("history blocking balance");
        }
        self.settle_ready(id);
    }
}
// Input/output is declared BEFORE the guard so abort/panic/unobserved return
// drops its real owners before releasing the blocking count. A dropped join
// future cannot pretend to cancel a running OS/SQLite operation.
struct BlockingValue<T> {
    value: Option<T>,
    guard: Option<BlockingGuard>,
}
struct BlockingGuard {
    inner: Arc<HistoryBackendControl>,
    id: Uuid,
}
impl Drop for BlockingGuard {
    fn drop(&mut self) {
        self.inner.release_block(self.id);
    }
}
async fn blocking_step<T: Send + 'static, U: Send + 'static>(
    inner: Arc<HistoryBackendControl>,
    id: Uuid,
    input: T,
    op: impl FnOnce(T) -> Result<U> + Send + 'static,
) -> Result<U> {
    {
        let mut s = inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
        ensure!(!s.closed, "history backend stopped");
        let e = s.entries.get_mut(&id).context("history worker missing")?;
        ensure!(
            !e.worker_done && !e.cancel.is_cancelled() && Instant::now() < e.until,
            "history worker stopped/expired"
        );
        e.blocking = e
            .blocking
            .checked_add(1)
            .context("history blocking count overflow")?;
    }
    let owned = BlockingValue {
        value: Some(input),
        guard: Some(BlockingGuard { inner, id }),
    };
    let mut result = tokio::task::spawn_blocking(move || {
        let mut owned = owned;
        let value = op(owned.value.take().expect("history blocking input"))?;
        Ok::<_, anyhow::Error>(BlockingValue {
            value: Some(value),
            guard: owned.guard.take(),
        })
    })
    .await
    .context("history blocking worker panicked")??;
    Ok(result.value.take().expect("history blocking output"))
}
async fn emit(
    inner: &Arc<HistoryBackendControl>,
    id: Uuid,
    stage: Stage,
    payload: Vec<u8>,
    guard: HistoryWriteGuard,
) -> Result<()> {
    ensure!(
        payload.len() <= MAX_HISTORY_QUERY_MESSAGE,
        "history payload too large"
    );
    let version = inner
        .state
        .lock()
        .map_err(|_| anyhow::anyhow!("history backend poisoned"))?
        .entries
        .get(&id)
        .context("history emission absent")?
        .version;
    let frame = serde_json::to_vec(&Envelope {
        version,
        id,
        stage,
        payload: String::from_utf8(payload)?,
    })?;
    ensure!(frame.len() <= MAX_ENVELOPE, "history envelope too large");
    let (tx, rx) = oneshot::channel();
    let until;
    {
        let mut s = inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history backend poisoned"))?;
        ensure!(
            !s.closed && s.outbox.len() < OUTBOX,
            "history outbox unavailable"
        );
        let e = s.entries.get_mut(&id).context("history emission absent")?;
        ensure!(
            !e.worker_done && !e.cancel.is_cancelled() && Instant::now() < e.until,
            "history emission expired/closed"
        );
        until = e.until.min(Instant::now() + inner.write_budget);
        e.writes += 1;
        s.outbox.push_back(HistoryEmission {
            inner: Arc::downgrade(inner),
            keepalive: None,
            id,
            frame,
            guard: Arc::new(guard),
            until,
            prepared: false,
            written: Some(tx),
            counted: true,
        });
    }
    inner.out_ready.notify_one();
    let reported = tokio::time::timeout_at(until.into(), rx).await;
    if !matches!(reported, Ok(Ok(()))) {
        inner.fail(id, HistoryBackendFailure::WriteUnavailable);
        anyhow::bail!("history original write not reported")
    }
    Ok(())
}
async fn incoming(rx: &mut mpsc::Receiver<Envelope>, stage: Stage) -> Result<Envelope> {
    let e = rx.recv().await.context("history inbox closed")?;
    ensure!(e.stage == stage, "history stage mismatch");
    Ok(e)
}
async fn drive_round(
    inner: Arc<HistoryBackendControl>,
    id: Uuid,
    role: Direction,
    version: u16,
    approval: HistoryQueryApproval,
    mut inbound: mpsc::Receiver<Envelope>,
    cancel: CancelToken,
) -> Result<HistoryBackendOutcome> {
    match role {
        Direction::SourceToTarget => {
            let (a, offer) = blocking_step(inner.clone(), id, approval, move |a| {
                if version == HISTORY_QUERY_VERSION {
                    a.begin_source()
                } else {
                    a.begin_source_with_consumption()
                }
            })
            .await?;
            emit(&inner, id, Stage::Offer, offer.encode()?, a.write_guard()).await?;
            let e = incoming(&mut inbound, Stage::Challenge).await?;
            let (a, confirm) = blocking_step(inner.clone(), id, (a, e.payload), |(a, p)| {
                a.confirm(HistoryChallenge::decode(p.as_bytes())?)
            })
            .await?;
            emit(
                &inner,
                id,
                Stage::Confirm,
                confirm.encode()?,
                a.write_guard(),
            )
            .await?;
            let e = incoming(&mut inbound, Stage::Result).await?;
            let (accepted, proof) =
                blocking_step(inner.clone(), id, (a, e.payload), move |(a, p)| {
                    let accepted = a.accept(HistoryResult::decode(p.as_bytes())?)?;
                    let proof = if version == HISTORY_QUERY_ACCEPTANCE_VERSION {
                        Some(
                            accepted
                                .consumption_proof()?
                                .context("history acceptance proof missing")?,
                        )
                    } else {
                        None
                    };
                    Ok((accepted, proof))
                })
                .await?;
            if let Some(proof) = proof {
                emit(
                    &inner,
                    id,
                    Stage::Accepted,
                    STANDARD_NO_PAD.encode(proof.encode()).into_bytes(),
                    accepted.write_guard(),
                )
                .await?;
            }
            Ok(HistoryBackendOutcome::SourceObservation(Box::new(
                accepted.observation().clone(),
            )))
        }
        Direction::TargetToSource => {
            let e = incoming(&mut inbound, Stage::Offer).await?;
            let (b, challenge) =
                blocking_step(inner.clone(), id, (approval, e.payload), move |(a, p)| {
                    let offer = HistoryOffer::decode(p.as_bytes())?;
                    if version == HISTORY_QUERY_VERSION {
                        a.accept_offer(offer)
                    } else {
                        a.accept_offer_with_consumption(offer)
                    }
                })
                .await?;
            emit(
                &inner,
                id,
                Stage::Challenge,
                challenge.encode()?,
                b.write_guard(),
            )
            .await?;
            let e = incoming(&mut inbound, Stage::Confirm).await?;
            let reply = blocking_step(
                inner.clone(),
                id,
                (b, e.payload, cancel),
                |(b, p, cancel)| {
                    let ticket = b.confirm(HistoryConfirm::decode(p.as_bytes())?)?;
                    ticket.resolve_existing(&cancel)
                },
            )
            .await?;
            let (reply, message) = blocking_step(inner.clone(), id, reply, |reply| {
                let message = reply.message()?;
                Ok((reply, message))
            })
            .await?;
            emit(
                &inner,
                id,
                Stage::Result,
                message.encode()?,
                reply.write_guard(),
            )
            .await?;
            if version == HISTORY_QUERY_ACCEPTANCE_VERSION {
                let e = incoming(&mut inbound, Stage::Accepted).await?;
                blocking_step(inner, id, (reply, e.payload), |(reply, payload)| {
                    ensure!(
                        payload.len() == 86,
                        "invalid history acceptance encoding length"
                    );
                    let decoded = STANDARD_NO_PAD.decode(payload.as_bytes())?;
                    let proof = HistoryConsumptionProof::decode(&decoded)?;
                    reply.verify_consumption(&proof)
                })
                .await?;
                Ok(HistoryBackendOutcome::TargetVerifiedSourceAcceptance)
            } else {
                drop(reply);
                Ok(HistoryBackendOutcome::TargetReplyWritten)
            }
        }
    }
}
struct OwnedRound {
    future: Option<Pin<Box<dyn Future<Output = Result<HistoryBackendOutcome>> + Send>>>,
    completion: WorkerCompletion,
}
impl OwnedRound {
    async fn run(mut self) {
        {
            let mut s = self
                .completion
                .inner
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(e) = s.entries.get_mut(&self.completion.id)
                && e.cause.is_none()
            {
                e.phase = HistoryBackendPhase::Running;
            }
        }
        let result = self.future.as_mut().expect("owned history future").await;
        drop(self.future.take());
        self.completion.finish(result, None);
    }
}
impl Drop for OwnedRound {
    fn drop(&mut self) {
        drop(self.future.take());
        self.completion.finish(
            Err(anyhow::anyhow!("history worker dropped")),
            Some(HistoryBackendFailure::WorkerDropped),
        );
    }
}
struct WorkerCompletion {
    inner: Arc<HistoryBackendControl>,
    id: Uuid,
    done: bool,
}
impl WorkerCompletion {
    fn finish(
        &mut self,
        result: Result<HistoryBackendOutcome>,
        forced: Option<HistoryBackendFailure>,
    ) {
        if !self.done {
            self.inner.worker_done(self.id, result, forced);
            self.done = true;
        }
    }
}
#[cfg(test)]
#[path = "history_query_backend_tests.rs"]
mod tests;
