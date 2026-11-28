use super::*;
use crate::{
    fleet::{
        auth::IdentityKey,
        protocol::{Direction, device_digest},
    },
    runtime::Runtime,
};
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const BUDGET: Duration = Duration::from_secs(30);
/// Only an actual local lookup is accepted. No SourceTaskHistory DTO input.
pub enum HistorySource<'a> {
    Existing(&'a Path),
    CurrentRuntime,
}
struct Entry {
    id: Uuid,
    request: Option<(Uuid, Uuid)>,
    active: bool,
}
struct State {
    closed: bool,
    entries: Vec<Entry>,
    lookups: usize,
    reads: usize,
}
#[derive(PartialEq, Eq)]
struct Trust {
    local: [u8; 32],
    peer: [u8; 32],
    endpoint: super::super::identity::PeerEndpoint,
}
pub(crate) struct QueryControl {
    runtime: Weak<Runtime>,
    gate: Arc<Mutex<()>>,
    identity: Arc<IdentityStore>,
    peer: HistoryQueryPeer,
    fleet: Uuid,
    local_device: [u8; 32],
    peer_device: [u8; 32],
    trust: Trust,
    id: Uuid,
    state: Mutex<State>,
    drained: Condvar,
}
impl QueryControl {
    fn read_trust(
        identity: &IdentityStore,
        peer: &HistoryQueryPeer,
    ) -> Result<(IdentityKey, Trust)> {
        let (fleet, device) = identity.issuance_scope();
        ensure!(
            device_digest(device)? != device_digest(&peer.device)?,
            "history peer reflects local device"
        );
        let peers = identity.peers()?;
        let approved = peers
            .iter()
            .find(|p| p.device() == peer.device)
            .context("history peer not enrolled")?;
        ensure!(
            approved.fingerprint(fleet)? == peer.fingerprint,
            "history peer fingerprint mismatch"
        );
        let endpoint = identity
            .endpoints_for(&peer.device)?
            .into_iter()
            .find(|e| e.slot() == peer.slot)
            .context("history approved endpoint missing")?;
        let local = identity.load_identity()?;
        ensure!(
            local.public() != approved.public_key(),
            "history identities must differ"
        );
        let trust = Trust {
            local: local.public(),
            peer: approved.public_key(),
            endpoint,
        };
        Ok((local, trust))
    }
    fn trust_current(&self) -> Result<IdentityKey> {
        let (key, now) = Self::read_trust(&self.identity, &self.peer)?;
        ensure!(now == self.trust, "history identity/pin/endpoint changed");
        Ok(key)
    }
    fn check_job(&self, j: &JobSpec, role: Direction) -> Result<()> {
        j.validate()?;
        let (mine, theirs) = match role {
            Direction::SourceToTarget => (j.source_device, j.target_device),
            Direction::TargetToSource => (j.target_device, j.source_device),
        };
        ensure!(
            j.fleet_id == self.fleet && mine == self.local_device && theirs == self.peer_device,
            "history local role/device mismatch"
        );
        Ok(())
    }
    fn live(&self, slot: &Slot) -> Result<()> {
        ensure!(
            !slot.faulted.load(Ordering::SeqCst) && Instant::now() < slot.until,
            "history query closed/expired"
        );
        let s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        ensure!(
            !s.closed && s.entries.iter().any(|e| e.id == slot.id && e.active),
            "history scope/approval retired"
        );
        Ok(())
    }
    fn operate<T>(&self, slot: &Slot, op: impl FnOnce(IdentityKey) -> Result<T>) -> Result<T> {
        let result = (|| {
            let r = self.runtime.upgrade().context("history Runtime gone")?;
            let _registry = r.fleet_history_guard()?;
            let _gate = self
                .gate
                .lock()
                .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
            self.live(slot)?;
            let key = self.trust_current()?;
            let value = op(key)?;
            self.trust_current()?;
            self.live(slot)?;
            Ok(value)
        })();
        if result.is_err() {
            slot.faulted.store(true, Ordering::SeqCst);
        }
        result
    }
    fn bind_request(&self, slot: &Slot, scope: Uuid, id: Uuid) -> Result<()> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        ensure!(
            !s.entries.iter().any(|e| e.request == Some((scope, id))),
            "history request replay"
        );
        let e = s
            .entries
            .iter_mut()
            .find(|e| e.id == slot.id && e.active)
            .context("history approval vanished")?;
        ensure!(e.request.is_none(), "history approval already used");
        e.request = Some((scope, id));
        Ok(())
    }
    fn begin_lookup(self: &Arc<Self>) -> Result<Lookup> {
        let r = self.runtime.upgrade().context("history Runtime gone")?;
        let _registry = r.fleet_history_guard()?;
        let _gate = self
            .gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        self.trust_current()?;
        let mut s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        ensure!(!s.closed, "history scope retired");
        ensure!(
            s.lookups + s.entries.iter().filter(|e| e.active).count() < MAX_HISTORY_QUERY_ACTIVE
                && s.entries.len() < MAX_HISTORY_QUERY_HISTORY,
            "history source lookups full"
        );
        s.lookups += 1;
        Ok(Lookup {
            control: self.clone(),
            active: true,
        })
    }
    fn begin_read(
        self: &Arc<Self>,
        slot: &Slot,
        cancel: &crate::fleet::sync_exec::CancelToken,
    ) -> Result<ReadOperation> {
        self.operate(slot, |_| {
            ensure!(!cancel.is_cancelled(), "history read cancelled");
            let mut s = self
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
            ensure!(!s.closed, "history query scope retired");
            // The confirmed ticket already owns an active slot. A read is not
            // a second admission; this count exists only for stop/drain.
            s.reads = s
                .reads
                .checked_add(1)
                .context("history read count overflow")?;
            Ok(ReadOperation(self.clone()))
        })
    }
    pub(crate) fn stop_admission(&self) -> Result<()> {
        self.state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?
            .closed = true;
        Ok(())
    }
    pub(crate) fn retired(&self) -> Result<bool> {
        let s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        Ok(s.closed && s.lookups == 0 && s.reads == 0 && !s.entries.iter().any(|e| e.active))
    }
    pub(crate) fn stop_and_drain(&self) -> Result<()> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        s.closed = true;
        while s.lookups != 0 || s.reads != 0 {
            s = self
                .drained
                .wait(s)
                .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        }
        Ok(())
    }
}
struct ReadOperation(Arc<QueryControl>);
impl Drop for ReadOperation {
    fn drop(&mut self) {
        let mut s = self
            .0
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.reads -= 1;
        self.0.drained.notify_all();
    }
}
struct Lookup {
    control: Arc<QueryControl>,
    active: bool,
}
impl Drop for Lookup {
    fn drop(&mut self) {
        if self.active {
            let mut s = self
                .control
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            s.lookups -= 1;
            self.control.drained.notify_all();
        }
    }
}
struct Slot {
    control: Arc<QueryControl>,
    id: Uuid,
    until: Instant,
    faulted: Arc<AtomicBool>,
}
/// Limited write-time trust check derived from an original live query slot.
/// It cannot recreate the owner, read history, encrypt, or sign anything.
pub(crate) struct HistoryWriteGuard {
    control: Arc<QueryControl>,
    id: Uuid,
    until: Instant,
    faulted: Arc<AtomicBool>,
}
impl Slot {
    fn write_guard(&self) -> HistoryWriteGuard {
        HistoryWriteGuard {
            control: self.control.clone(),
            id: self.id,
            until: self.until,
            faulted: self.faulted.clone(),
        }
    }
}
impl HistoryWriteGuard {
    pub(crate) fn check(&self) -> Result<()> {
        let result = (|| {
            let runtime = self
                .control
                .runtime
                .upgrade()
                .context("history Runtime gone")?;
            let _registry = runtime.fleet_history_guard()?;
            let _gate = self
                .control
                .gate
                .lock()
                .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
            ensure!(
                !self.faulted.load(Ordering::SeqCst) && Instant::now() < self.until,
                "history emission closed/expired"
            );
            self.control.trust_current()?;
            let state = self
                .control
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
            ensure!(
                !state.closed && state.entries.iter().any(|e| e.id == self.id && e.active),
                "history emission owner retired"
            );
            drop(state);
            self.control.trust_current()?;
            ensure!(Instant::now() < self.until, "history emission expired");
            Ok(())
        })();
        if result.is_err() {
            self.faulted.store(true, Ordering::SeqCst);
        }
        result
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut s = self
            .control
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(e) = s.entries.iter_mut().find(|e| e.id == self.id) {
            e.active = false;
        }
        self.control.drained.notify_all();
    }
}
/// Explicit native scope. Drop cuts admission; Runtime shutdown drains accepted
/// source-history preparations and confirmed reads, but does not wait for idle
/// owners or promise immediate
/// erasure of externally held keys. No automatic scope/reconnect replacement.
pub struct HistoryQueryScope {
    control: Arc<QueryControl>,
}
impl Drop for HistoryQueryScope {
    fn drop(&mut self) {
        let _ = self.control.stop_admission();
    }
}
impl HistoryQueryScope {
    pub(crate) fn create(
        r: &Arc<Runtime>,
        gate: Arc<Mutex<()>>,
        identity: Arc<IdentityStore>,
        peer: HistoryQueryPeer,
    ) -> Result<Self> {
        ensure!(
            cfg!(any(windows, target_os = "linux")),
            "native history queries unsupported on this platform"
        );
        let (_, trust) = QueryControl::read_trust(&identity, &peer)?;
        let (fleet, device) = identity.issuance_scope();
        let local_device = device_digest(device)?;
        let peer_device = device_digest(&peer.device)?;
        Ok(Self {
            control: Arc::new(QueryControl {
                runtime: Arc::downgrade(r),
                gate,
                identity,
                peer,
                fleet,
                local_device,
                peer_device,
                trust,
                id: Uuid::new_v4(),
                state: Mutex::new(State {
                    closed: false,
                    entries: vec![],
                    lookups: 0,
                    reads: 0,
                }),
                drained: Condvar::new(),
            }),
        })
    }
    pub(crate) fn backend_binding(&self, runtime: &Runtime) -> Result<(String, String)> {
        let original = self
            .control
            .runtime
            .upgrade()
            .context("history Runtime gone")?;
        ensure!(
            std::ptr::eq(original.as_ref(), runtime),
            "history backend requires the same Runtime"
        );
        let state = self
            .control
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        ensure!(!state.closed, "history scope retired");
        let (_, device) = self.control.identity.issuance_scope();
        Ok((device.to_owned(), self.control.peer.device.clone()))
    }
    pub(crate) fn retry_binding(&self) -> ([u8; 32], [u8; 32], &str) {
        let trust = &self.control.trust;
        (trust.local, trust.peer, trust.endpoint.url())
    }
    pub(crate) fn control(&self) -> Weak<QueryControl> {
        Arc::downgrade(&self.control)
    }
    pub fn scope(&self) -> Uuid {
        self.control.id
    }
    pub fn close(&self) -> Result<()> {
        self.control.stop_and_drain()
    }
    fn approve(
        &self,
        job: JobSpec,
        role: Direction,
        target: Option<PathBuf>,
        source_revision: Option<u64>,
        until: Instant,
        mut lookup: Option<&mut Lookup>,
    ) -> Result<HistoryQueryApproval> {
        self.control.check_job(&job, role)?;
        let r = self
            .control
            .runtime
            .upgrade()
            .context("history Runtime gone")?;
        let _registry = r.fleet_history_guard()?;
        let _gate = self
            .control
            .gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        self.control.trust_current()?;
        ensure!(
            Instant::now() < until,
            "history approval expired during preparation"
        );
        let mut s = self
            .control
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
        ensure!(
            !s.closed
                && s.entries.len() < MAX_HISTORY_QUERY_HISTORY
                && s.entries.iter().filter(|e| e.active).count() + s.lookups
                    < MAX_HISTORY_QUERY_ACTIVE + usize::from(lookup.is_some()),
            "history scope closed/full"
        );
        let id = Uuid::new_v4();
        ensure!(
            !s.entries.iter().any(|e| e.id == id),
            "history approval id collision"
        );
        if let Some(prepared) = lookup.as_mut() {
            ensure!(
                prepared.active && Arc::ptr_eq(&prepared.control, &self.control) && s.lookups > 0,
                "history lookup reservation mismatch"
            );
            s.lookups -= 1;
            prepared.active = false;
        }
        s.entries.push(Entry {
            id,
            request: None,
            active: true,
        });
        drop(s);
        Ok(HistoryQueryApproval {
            slot: Slot {
                control: self.control.clone(),
                id,
                until,
                faulted: Arc::new(AtomicBool::new(false)),
            },
            job,
            role,
            target,
            source_revision,
            source_task: None,
            source_database: None,
            source_request_reserved: AtomicBool::new(false),
            target_database: None,
        })
    }
    /// Read the real source DB before registry/gate approval. This cannot import a
    /// history DTO, initialize schema, or choose the peer from an absent old ACK.
    pub fn approve_source(
        &self,
        job: JobSpec,
        selector: HistoryTaskSelector,
        source: HistorySource<'_>,
    ) -> Result<HistoryQueryApproval> {
        self.control.check_job(&job, Direction::SourceToTarget)?;
        let until = Instant::now() + BUDGET;
        let mut lookup = self.control.begin_lookup()?;
        let (history, source_database) = match source {
            HistorySource::Existing(path) => {
                crate::fleet::source_task_journal::read_existing_query_history(path, selector)?
            }
            HistorySource::CurrentRuntime => {
                let r = self
                    .control
                    .runtime
                    .upgrade()
                    .context("history Runtime gone")?;
                r.fleet_mcp()?
                    .context("history source MCP journal unavailable")?
                    .read_history_query(selector)?
            }
        };
        ensure!(
            history.transfer_id == job.transfer_id
                && history.file_id == job.file_id
                && history.job_digest == job.digest()?
                && history.planned_bytes == job.bytes_total,
            "original job differs from fenced source history"
        );
        let mut approval = self.approve(
            job,
            Direction::SourceToTarget,
            None,
            Some(history.revision),
            until,
            Some(&mut lookup),
        )?;
        approval.source_task = Some(history.task_id);
        approval.source_database = Some(source_database);
        Ok(approval)
    }
    /// Explicit query-only approval of an EXISTING local private DB object.
    /// Retains original File/parent identity, but does not open SQL, initialize
    /// schema, acquire its owner fence or read history before Confirm.
    pub fn approve_target_history(
        &self,
        job: JobSpec,
        database: &Path,
    ) -> Result<HistoryQueryApproval> {
        self.control.check_job(&job, Direction::TargetToSource)?;
        let until = Instant::now() + BUDGET;
        let mut preparation = self.control.begin_lookup()?;
        let runtime = self
            .control
            .runtime
            .upgrade()
            .context("history Runtime gone")?;
        let binding = super::read::ApprovedDatabase::bind(&runtime, database)?;
        let mut approval = self.approve(
            job,
            Direction::TargetToSource,
            Some(database.to_path_buf()),
            None,
            until,
            Some(&mut preparation),
        )?;
        approval.target_database = Some(binding);
        Ok(approval)
    }
    /// The path is an explicit LOCAL descriptor only; no target DB/file is opened.
    pub fn approve_target(&self, job: JobSpec, database: &Path) -> Result<HistoryQueryApproval> {
        crate::fleet::fence::local_path(database)?;
        self.approve(
            job,
            Direction::TargetToSource,
            Some(database.to_path_buf()),
            None,
            Instant::now() + BUDGET,
            None,
        )
    }
}
/// Not a FileGrant/SetupLease or restorable permission.
/// ```compile_fail
/// fn no_clone(x:ferroc::fleet::history_query::HistoryQueryApproval){let _=x.clone();}
/// ```
pub struct HistoryQueryApproval {
    slot: Slot,
    job: JobSpec,
    role: Direction,
    target: Option<PathBuf>,
    source_revision: Option<u64>,
    source_task: Option<Uuid>,
    source_database: Option<crate::fleet::source_task_journal::SourceDatabaseBinding>,
    source_request_reserved: AtomicBool,
    target_database: Option<super::read::ApprovedDatabase>,
}
impl HistoryQueryApproval {
    pub(crate) fn backend_admission(
        &self,
        scope: &HistoryQueryScope,
        role: Direction,
    ) -> Result<(Instant, [u8; 32])> {
        ensure!(
            Arc::ptr_eq(&self.slot.control, &scope.control) && self.role == role,
            "history approval belongs to another scope/role"
        );
        self.slot.control.live(&self.slot)?;
        self.slot.control.trust_current()?;
        match role {
            Direction::SourceToTarget => ensure!(
                self.source_revision.is_some(),
                "source history approval missing"
            ),
            Direction::TargetToSource => ensure!(
                self.target_database.is_some(),
                "target history object approval missing"
            ),
        }
        Ok((self.slot.until, self.job.digest()?))
    }

    /// Persist source-local use before starting a query worker or network session.
    /// This cannot produce a lease, ticket or target authority. A committed use
    /// remains spent if later trust/stop checks or worker admission fail.
    pub fn reserve_source_request(
        &self,
        request_id: Uuid,
        journal: &crate::fleet::source_task_journal::SourceTaskJournal,
    ) -> Result<()> {
        let control = &self.slot.control;
        let _operation = control.operate(&self.slot, |_| {
            ensure!(
                self.role == Direction::SourceToTarget,
                "source request admission requires source approval"
            );
            let mut state = control
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("history state poisoned"))?;
            state.reads = state
                .reads
                .checked_add(1)
                .context("history admission count overflow")?;
            Ok(ReadOperation(control.clone()))
        })?;
        let request = control.operate(&self.slot, |_| {
            ensure!(
                self.source_request_reserved
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok(),
                "source history approval already spent"
            );
            let trust = &control.trust;
            Ok(crate::fleet::source_task_journal::SourceRequestUse {
                version: 1,
                request_id,
                scope: control.id,
                task_id: self.source_task.context("source task binding absent")?,
                source_revision: self.source_revision.context("source revision absent")?,
                job: JobKey::from_job(&self.job),
                job_digest: self.job.digest()?,
                planned_bytes: self.job.bytes_total,
                local_identity: trust.local,
                peer_identity: trust.peer,
                endpoint_digest: Sha256::digest(trust.endpoint.url().as_bytes()).into(),
            })
        })?;
        // No registry or fs_gate lock spans SQLite. Operation ownership keeps
        // shutdown draining until the synchronous use commit has finished.
        let result = journal.reserve_history_request(
            self.source_database
                .as_ref()
                .context("approved source database absent")?,
            &request,
        );
        if result.is_err() {
            self.slot.faulted.store(true, Ordering::SeqCst);
        }
        result?;
        control.operate(&self.slot, |_| Ok(()))
    }

    pub fn source_history_revision(&self) -> Option<u64> {
        self.source_revision
    }
    pub fn begin_source(self) -> Result<(PendingHistorySource, HistoryOffer)> {
        self.begin_source_with(QuerySecret::generate(), HISTORY_QUERY_VERSION)
    }
    /// Explicit native opt-in. A v1-only target will reject the resulting offer.
    pub fn begin_source_with_consumption(self) -> Result<(PendingHistorySource, HistoryOffer)> {
        self.begin_source_with(QuerySecret::generate(), HISTORY_QUERY_ACCEPTANCE_VERSION)
    }
    fn begin_source_with(
        self,
        secret: QuerySecret,
        version: u16,
    ) -> Result<(PendingHistorySource, HistoryOffer)> {
        let control = self.slot.control.clone();
        let offer = control.operate(&self.slot, |key| {
            ensure!(
                self.role == Direction::SourceToTarget && self.source_revision.is_some(),
                "history source approval required"
            );
            control.bind_request(&self.slot, control.id, self.slot.id)?;
            let mut o = HistoryOffer {
                version,
                context: QueryContext::from_job(&self.job)?,
                request_id: self.slot.id,
                source_scope: control.id,
                source_identity: control.trust.local,
                target_identity: control.trust.peer,
                source_ephemeral: secret.public(),
                signature: vec![0; 64],
            };
            o.signature = key
                .sign_history_query_message(&SigningMessage::Offer(&o))?
                .to_vec();
            Ok(o)
        })?;
        let message = offer.clone();
        Ok((
            PendingHistorySource {
                approval: self,
                secret,
                offer,
            },
            message,
        ))
    }
    pub fn accept_offer(
        self,
        offer: HistoryOffer,
    ) -> Result<(PendingHistoryTarget, HistoryChallenge)> {
        self.accept_offer_for_version(offer, HISTORY_QUERY_VERSION)
    }
    /// Explicit native opt-in. An incoming v1 offer cannot downgrade this mode.
    pub fn accept_offer_with_consumption(
        self,
        offer: HistoryOffer,
    ) -> Result<(PendingHistoryTarget, HistoryChallenge)> {
        self.accept_offer_for_version(offer, HISTORY_QUERY_ACCEPTANCE_VERSION)
    }
    fn accept_offer_for_version(
        self,
        offer: HistoryOffer,
        version: u16,
    ) -> Result<(PendingHistoryTarget, HistoryChallenge)> {
        let mut nonce = [0; 32];
        OsRng.fill_bytes(&mut nonce);
        self.accept_offer_with(offer, QuerySecret::generate(), nonce, version)
    }
    fn accept_offer_with(
        self,
        offer: HistoryOffer,
        secret: QuerySecret,
        nonce: [u8; 32],
        version: u16,
    ) -> Result<(PendingHistoryTarget, HistoryChallenge)> {
        let control = self.slot.control.clone();
        let challenge = control.operate(&self.slot, |key| {
            ensure!(
                self.role == Direction::TargetToSource && self.target.is_some(),
                "history target approval required"
            );
            offer.shape()?;
            ensure!(
                offer.version == version,
                "history query version differs from local selection"
            );
            ensure!(
                offer.context == QueryContext::from_job(&self.job)?
                    && offer.source_identity == control.trust.peer
                    && offer.target_identity == control.trust.local
                    && offer.source_scope != control.id,
                "history offer differs from local approval"
            );
            verify(&offer.source_identity, &offer.bytes()?, &offer.signature)?;
            control.bind_request(&self.slot, offer.source_scope, offer.request_id)?;
            let mut c = HistoryChallenge {
                version,
                offer_digest: offer.digest()?,
                target_scope: control.id,
                nonce,
                target_ephemeral: secret.public(),
                signature: vec![0; 64],
            };
            c.signature = key
                .sign_history_query_message(&SigningMessage::Challenge(&offer, &c))?
                .to_vec();
            Ok(c)
        })?;
        let message = challenge.clone();
        Ok((
            PendingHistoryTarget {
                approval: self,
                secret,
                offer,
                challenge,
            },
            message,
        ))
    }
}
pub struct PendingHistorySource {
    approval: HistoryQueryApproval,
    secret: QuerySecret,
    offer: HistoryOffer,
}
impl PendingHistorySource {
    pub(crate) fn write_guard(&self) -> HistoryWriteGuard {
        self.approval.slot.write_guard()
    }

    pub fn offer(&self) -> Result<HistoryOffer> {
        self.approval
            .slot
            .control
            .operate(&self.approval.slot, |_| Ok(self.offer.clone()))
    }
    pub fn confirm(
        self,
        challenge: HistoryChallenge,
    ) -> Result<(AwaitingHistoryResult, HistoryConfirm)> {
        let control = self.approval.slot.control.clone();
        let (keys, confirmation) = control.operate(&self.approval.slot, |_| {
            verify(
                &self.offer.target_identity,
                &challenge.bytes(&self.offer)?,
                &challenge.signature,
            )?;
            let keys = self
                .secret
                .keys(challenge.target_ephemeral, &self.offer, &challenge)?;
            let confirmation = HistoryConfirm {
                version: self.offer.version,
                challenge_digest: challenge.digest(&self.offer)?,
                ciphertext: seal(
                    &keys.confirm,
                    &aad(1, &self.offer, &challenge)?,
                    read_command(self.offer.version)?,
                )?,
            };
            Ok((keys, confirmation))
        })?;
        let out = confirmation.clone();
        Ok((
            AwaitingHistoryResult {
                approval: self.approval,
                offer: self.offer,
                challenge,
                result_key: keys.result,
                confirmation,
            },
            out,
        ))
    }
}
pub struct PendingHistoryTarget {
    approval: HistoryQueryApproval,
    secret: QuerySecret,
    offer: HistoryOffer,
    challenge: HistoryChallenge,
}
impl PendingHistoryTarget {
    pub(crate) fn write_guard(&self) -> HistoryWriteGuard {
        self.approval.slot.write_guard()
    }

    pub fn challenge(&self) -> Result<HistoryChallenge> {
        self.approval
            .slot
            .control
            .operate(&self.approval.slot, |_| Ok(self.challenge.clone()))
    }
    pub fn confirm(self, confirmation: HistoryConfirm) -> Result<TargetHistoryReadTicket> {
        let control = self.approval.slot.control.clone();
        let keys = control.operate(&self.approval.slot, |_| {
            confirmation.shape()?;
            ensure!(
                confirmation.version == self.offer.version
                    && confirmation.challenge_digest == self.challenge.digest(&self.offer)?,
                "history confirmation belongs to another round"
            );
            let keys =
                self.secret
                    .keys(self.offer.source_ephemeral, &self.offer, &self.challenge)?;
            ensure!(
                open(
                    &keys.confirm,
                    &aad(1, &self.offer, &self.challenge)?,
                    &confirmation.ciphertext
                )?
                .as_slice()
                    == read_command(self.offer.version)?,
                "history confirm is not a read request"
            );
            Ok(keys)
        })?;
        Ok(TargetHistoryReadTicket {
            approval: self.approval,
            offer: self.offer,
            challenge: self.challenge,
            result_key: keys.result,
        })
    }
}
/// One-shot confirmed query request; no File, SQL connection or DATA method.
/// A retained native DB-object approval enables exactly one existing-schema
/// read. Descriptor-only approvals can still return only unresolved. No public
/// caller can inject a LocalTargetHistory/receipt or supply a SQL callback.
/// ```compile_fail
/// fn no_clone(x:ferroc::fleet::history_query::TargetHistoryReadTicket){let _=x.clone();}
/// ```
pub struct TargetHistoryReadTicket {
    approval: HistoryQueryApproval,
    offer: HistoryOffer,
    challenge: HistoryChallenge,
    result_key: Zeroizing<[u8; 32]>,
}
pub struct HistoryReadDescription<'a> {
    job: &'a JobSpec,
    database: &'a Path,
}
impl HistoryReadDescription<'_> {
    pub fn job(&self) -> &JobSpec {
        self.job
    }
    pub fn database(&self) -> &Path {
        self.database
    }
}
impl TargetHistoryReadTicket {
    pub fn description(&self) -> Result<HistoryReadDescription<'_>> {
        self.approval
            .slot
            .control
            .operate(&self.approval.slot, |_| {
                Ok(HistoryReadDescription {
                    job: &self.approval.job,
                    database: self
                        .approval
                        .target
                        .as_deref()
                        .context("history DB descriptor missing")?,
                })
            })
    }
    /// Consume this confirmed ticket in one existing-schema read under a NEW
    /// native fence. Busy/unknown/corrupt history is unresolved, never proof of
    /// non-settlement. No Host construction, retry, migration or SQL writes.
    pub fn resolve_existing(
        self,
        cancel: &crate::fleet::sync_exec::CancelToken,
    ) -> Result<TargetHistoryReply> {
        self.resolve_inner(cancel, None, || Ok(()))
    }
    /// Consume through the SAME Runtime's already attached Host/fence. An
    /// independent Host or DB cannot be substituted, even for an identical job.
    pub fn resolve_attached(
        self,
        host: &crate::fleet::host::FleetHost<'_>,
        cancel: &crate::fleet::sync_exec::CancelToken,
    ) -> Result<TargetHistoryReply> {
        self.resolve_inner(cancel, Some(host), || Ok(()))
    }
    // Private post-read seam for deterministic lifecycle tests. Public callers
    // cannot supply DTOs, callbacks, connections or replacement DB paths.
    fn resolve_inner(
        self,
        cancel: &crate::fleet::sync_exec::CancelToken,
        host: Option<&crate::fleet::host::FleetHost<'_>>,
        after_read: impl FnOnce() -> Result<()>,
    ) -> Result<TargetHistoryReply> {
        let control = self.approval.slot.control.clone();
        let runtime = control.runtime.upgrade().context("history Runtime gone")?;
        let operation = control.begin_read(&self.approval.slot, cancel)?;
        let approved = self
            .approval
            .target_database
            .as_ref()
            .context("history read requires explicit existing-object approval")?;
        // Never retain registry/gate while taking a DB mutex or doing SQL.
        approved.check(&runtime)?;
        if let Some(host) = host {
            host.check_history_query_runtime(&runtime)?;
        }
        let key = JobKey::from_job(&self.approval.job);
        let observed = match host {
            Some(host) => host.observe_query_history(&runtime, approved, &key),
            None => approved.read_cold(&key),
        };
        after_read()?;
        ensure!(!cancel.is_cancelled(), "history read cancelled");
        approved.check(&runtime)?;
        let body = match observed {
            Ok(Some(history)) => ResultBody::TargetHistory(history),
            Ok(None) | Err(_) => ResultBody::Unresolved(HistoryQueryUnresolved::Unavailable),
        };
        let reply = self.finish_checked(body, Some(cancel))?;
        // Both DB locks/native cold fence have been dropped before finish;
        // retain this operation through final trust checks and reply encoding.
        drop(operation);
        Ok(reply)
    }
    pub fn finish_unresolved(self, reason: HistoryQueryUnresolved) -> Result<TargetHistoryReply> {
        self.finish(ResultBody::Unresolved(reason))
    }
    fn finish(self, body: ResultBody) -> Result<TargetHistoryReply> {
        self.finish_checked(body, None)
    }
    fn finish_checked(
        self,
        body: ResultBody,
        cancel: Option<&crate::fleet::sync_exec::CancelToken>,
    ) -> Result<TargetHistoryReply> {
        let consumption_nonce = if self.offer.version == HISTORY_QUERY_ACCEPTANCE_VERSION {
            let mut nonce = Zeroizing::new([0; 32]);
            OsRng.fill_bytes(nonce.as_mut());
            Some(nonce)
        } else {
            None
        };
        let control = self.approval.slot.control.clone();
        let (message, acceptance) = control.operate(&self.approval.slot, |_| {
            ensure!(
                !cancel.is_some_and(|c| c.is_cancelled()),
                "history read cancelled"
            );
            body.validate(&self.approval.job)?;
            let mut plain = Zeroizing::new(Vec::new());
            let with_consumption = self.offer.version == HISTORY_QUERY_ACCEPTANCE_VERSION;
            if with_consumption {
                plain.extend_from_slice(consumption_nonce.as_ref().unwrap().as_ref());
            }
            serde_json::to_writer(&mut *plain, &body)?;
            let message = HistoryResult {
                version: self.offer.version,
                challenge_digest: self.challenge.digest(&self.offer)?,
                ciphertext: seal(
                    &self.result_key,
                    &aad(2, &self.offer, &self.challenge)?,
                    &plain,
                )?,
            };
            message.shape()?;
            ensure!(
                !cancel.is_some_and(|c| c.is_cancelled()),
                "history read cancelled"
            );
            let acceptance = with_consumption
                .then(|| {
                    ResultAcceptance::new(
                        &self.offer,
                        &message,
                        consumption_nonce.as_ref().unwrap(),
                    )
                })
                .transpose()?;
            Ok((message, acceptance))
        })?;
        Ok(TargetHistoryReply {
            slot: self.approval.slot,
            message,
            acceptance: acceptance.map(Box::new),
        })
    }
}
pub struct TargetHistoryReply {
    slot: Slot,
    message: HistoryResult,
    acceptance: Option<Box<ResultAcceptance>>,
}
impl TargetHistoryReply {
    pub(crate) fn write_guard(&self) -> HistoryWriteGuard {
        self.slot.write_guard()
    }

    pub fn message(&self) -> Result<HistoryResult> {
        self.slot
            .control
            .operate(&self.slot, |_| Ok(self.message.clone()))
    }

    /// Consume this live reply to verify the source's acceptance of this query result.
    /// A successful verification confers no journal or DATA authority.
    pub fn verify_consumption(self, proof: &HistoryConsumptionProof) -> Result<()> {
        self.slot.control.operate(&self.slot, |_| {
            let acceptance = self
                .acceptance
                .as_ref()
                .context("history result has no consumption mode")?;
            verify(&acceptance.source_identity, &acceptance.bytes(), &proof.0)
        })
    }
}
pub struct AwaitingHistoryResult {
    approval: HistoryQueryApproval,
    offer: HistoryOffer,
    challenge: HistoryChallenge,
    result_key: Zeroizing<[u8; 32]>,
    confirmation: HistoryConfirm,
}
impl AwaitingHistoryResult {
    pub(crate) fn write_guard(&self) -> HistoryWriteGuard {
        self.approval.slot.write_guard()
    }

    pub fn confirmation(&self) -> Result<HistoryConfirm> {
        self.approval
            .slot
            .control
            .operate(&self.approval.slot, |_| Ok(self.confirmation.clone()))
    }
    pub fn accept(self, message: HistoryResult) -> Result<CompletedHistoryQuery> {
        let control = self.approval.slot.control.clone();
        let (observation, digest, proof) = control.operate(&self.approval.slot, |key| {
            message.shape()?;
            ensure!(
                message.version == self.offer.version
                    && message.challenge_digest == self.challenge.digest(&self.offer)?,
                "history result belongs to another round"
            );
            let plain = open(
                &self.result_key,
                &aad(2, &self.offer, &self.challenge)?,
                &message.ciphertext,
            )?;
            let (body, acceptance): (ResultBody, _) =
                if self.offer.version == HISTORY_QUERY_ACCEPTANCE_VERSION {
                    let (nonce, body) = plain
                        .split_first_chunk::<32>()
                        .context("history result consumption challenge is absent")?;
                    (
                        serde_json::from_slice(body)?,
                        Some(ResultAcceptance::new(&self.offer, &message, nonce)?),
                    )
                } else {
                    (serde_json::from_slice(&plain)?, None)
                };
            body.validate(&self.approval.job)?;
            let result_digest = message.digest()?;
            let observation = HistoryQueryObservation {
                observation_scope: "authenticatedTargetHistoryAtQuery",
                request_id: self.offer.request_id,
                source_scope: self.offer.source_scope,
                target_scope: self.challenge.target_scope,
                job_key: JobKey::from_job(&self.approval.job),
                job_digest: self.approval.job.digest()?,
                result_digest,
                result: body,
                remote_ack_delivery: RemoteAckDelivery::Unknown,
            };
            let proof = acceptance
                .map(|a| {
                    key.sign_history_query_message(&SigningMessage::ResultAccepted(&a))
                        .map(HistoryConsumptionProof)
                })
                .transpose()?;
            Ok((observation, result_digest, proof))
        })?;
        Ok(CompletedHistoryQuery {
            slot: self.approval.slot,
            observation,
            result_digest: digest,
            proof: proof.map(Box::new),
        })
    }
}
/// Cached descriptive result, not restorable crypto authority or DATA completion.
pub struct CompletedHistoryQuery {
    slot: Slot,
    observation: HistoryQueryObservation,
    result_digest: [u8; 32],
    proof: Option<Box<HistoryConsumptionProof>>,
}
impl CompletedHistoryQuery {
    pub(crate) fn write_guard(&self) -> HistoryWriteGuard {
        self.slot.write_guard()
    }

    /// Historical accepted observation remains readable after stop. Reading it is
    /// not a new authentication, task liveness or current peer/file assertion.
    pub fn observation(&self) -> &HistoryQueryObservation {
        &self.observation
    }
    /// Read the cached signature only within the original, still trusted approval.
    pub fn consumption_proof(&self) -> Result<Option<HistoryConsumptionProof>> {
        self.slot
            .control
            .operate(&self.slot, |_| Ok(self.proof.as_deref().cloned()))
    }
    pub fn accept_duplicate(&self, message: &HistoryResult) -> Result<&HistoryQueryObservation> {
        self.slot.control.operate(&self.slot, |_| {
            ensure!(
                message.digest()? == self.result_digest,
                "different final history result"
            );
            Ok(&self.observation)
        })
    }
}
#[cfg(test)]
#[path = "history_query_tests.rs"]
pub(crate) mod tests;
