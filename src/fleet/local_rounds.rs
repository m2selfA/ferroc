//! Native LOCAL fresh round admission for an existing configured Runtime.
//! Neither requests nor wire messages can construct this registry or choose
//! identity, peer trust, transfer policy, role clock or activation state.
use super::{
    identity::{IdentityStore, PeerEndpoint},
    job::{LeaseProfile, ValidatedGrant},
    protocol::Direction,
    setup_agent::{ConfiguredSetupPeer, LocalSetupApproval},
    setup_config::{ProvisionedRound, RoleFile, TransferPlan},
    setup_lease::ApprovedLocalClock,
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::{mpsc, oneshot, watch};
use uuid::Uuid;
const HISTORY: usize = 64;
const COMMANDS: usize = 4;

/// Historical local activation, not setup completion, lease or remote consent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalRoundActivation {
    SourceSelectable,
    TargetArmed,
}
/// One native observer. Not Clone/Deserialize and never a task or IO owner.
pub struct LocalRoundAdmission {
    id: Uuid,
    result: oneshot::Receiver<Result<LocalRoundActivation>>,
    stopped: watch::Receiver<bool>,
}
impl LocalRoundAdmission {
    pub fn round_id(&self) -> Uuid {
        self.id
    }
    /// Wait for the current connection to perform activation. Enqueue alone is
    /// not success. Dropping this observer cannot undo already accepted work.
    pub async fn wait(mut self) -> Result<LocalRoundActivation> {
        ensure!(!*self.stopped.borrow(), "local round connection stopped");
        tokio::select! { biased;
            _ = self.stopped.changed() => anyhow::bail!("local round connection stopped"),
            value = &mut self.result => value.context("local activation was not performed")?,
        }
    }
}
#[derive(Clone, Copy)]
enum Mode {
    Static,
    Pending(Uuid),
    Active(Uuid, LocalRoundActivation),
    Spent,
}
struct Entry {
    round: Arc<ProvisionedRound>,
    mode: Mode,
}
impl Entry {
    fn spend(&mut self) {
        self.mode = Mode::Spent;
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(binding) = &self.round.directory {
            binding.close();
        }
    }
}
struct Session {
    scope: Uuid,
    origin: String,
    commands: mpsc::Sender<LocalActivation>,
    stop: watch::Sender<bool>,
}
struct State {
    directory_history: super::directory_history::History,
    closed: bool,
    runtime: Option<Weak<Runtime>>,
    session: Option<Session>,
    entries: BTreeMap<Uuid, Entry>,
    jobs: HashSet<[u8; 32]>,
    grants: HashSet<[u8; 32]>,
    bindings: HashSet<(Uuid, Uuid)>,
}
pub(crate) struct LocalRoundRegistry {
    identity: Arc<IdentityStore>,
    peer: ConfiguredSetupPeer,
    plan: Option<Arc<TransferPlan>>,
    data_routes: bool,
    state: Mutex<State>,
}
/// Trusted in-process command; no wire decoder/serializer exists for it.
pub(crate) struct LocalActivation {
    pub(crate) round: Arc<ProvisionedRound>,
    scope: Uuid,
    registry: Weak<LocalRoundRegistry>,
    result: Option<oneshot::Sender<Result<LocalRoundActivation>>>,
}
impl LocalActivation {
    pub(crate) fn approval(&self, runtime: &Arc<Runtime>) -> Result<LocalSetupApproval> {
        runtime.check_fleet_local_activation(self)
    }
    /// Caller holds this Runtime's registry -> real filesystem gate.
    pub(crate) fn check_under_gate(&self, runtime: &Arc<Runtime>) -> Result<LocalSetupApproval> {
        let registry = self
            .registry
            .upgrade()
            .context("local round registry gone")?;
        let origin = registry.pending(runtime, self.scope, &self.round)?;
        let local = registry.local(&self.round)?;
        validate_local(runtime, &local, self.round.role, &origin)?;
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(directory) = &self.round.directory {
            directory.check_under_gate(runtime, &self.round.proposal, self.round.role)?;
        }
        Ok(local)
    }
    /// Caller holds this Runtime's registry -> real filesystem gate.
    pub(crate) fn finish_under_gate(
        &self,
        runtime: &Arc<Runtime>,
        result: Result<LocalRoundActivation>,
    ) -> Result<LocalRoundActivation> {
        let registry = self
            .registry
            .upgrade()
            .context("local round registry gone")?;
        let current = result.and_then(|value| {
            self.check_under_gate(runtime)?;
            Ok(value)
        });
        registry.activate(runtime, self.scope, &self.round, current)
    }
    /// Only the session calls this after backend arming or source selection
    /// registration actually happened. Prepared/leased/delivered remain separate.
    pub(crate) fn finish(
        mut self,
        runtime: &Arc<Runtime>,
        result: Result<LocalRoundActivation>,
    ) -> bool {
        let value = runtime.finish_fleet_local_activation(&self, result);
        let accepted = value.is_ok();
        if !accepted && let Some(registry) = self.registry.upgrade() {
            registry.reject(self.scope, self.round.id);
        }
        if let Some(reply) = self.result.take() {
            let _ = reply.send(value);
        }
        accepted
    }
}
impl Drop for LocalActivation {
    fn drop(&mut self) {
        if self.result.is_some()
            && let Some(registry) = self.registry.upgrade()
        {
            registry.reject(self.scope, self.round.id);
        }
    }
}
pub(crate) struct LocalRoundSession {
    registry: Arc<LocalRoundRegistry>,
    scope: Uuid,
}
impl LocalRoundSession {
    pub(crate) fn close(&mut self) {
        self.registry.end_session(self.scope);
    }
}
impl Drop for LocalRoundSession {
    fn drop(&mut self) {
        self.close();
    }
}
impl LocalRoundRegistry {
    pub(crate) fn new(
        identity: Arc<IdentityStore>,
        peer: ConfiguredSetupPeer,
        plan: Option<Arc<TransferPlan>>,
        data_routes: bool,
        rounds: Vec<ProvisionedRound>,
    ) -> Result<Arc<Self>> {
        let mut state = State {
            directory_history: super::directory_history::History::new(
                super::directory_history::Domain::LocalRound,
            ),
            closed: false,
            runtime: None,
            session: None,
            entries: BTreeMap::new(),
            jobs: HashSet::new(),
            grants: HashSet::new(),
            bindings: HashSet::new(),
        };
        for round in rounds {
            let binding = &round.proposal.grant().binding;
            ensure!(
                state.entries.len() < HISTORY
                    && !state.entries.contains_key(&round.id)
                    && state.jobs.insert(round.proposal.job().digest()?)
                    && state.grants.insert(round.proposal.digest())
                    && state
                        .bindings
                        .insert((binding.authorization_id, binding.key_epoch)),
                "duplicate local expected round"
            );
            state.entries.insert(
                round.id,
                Entry {
                    round: Arc::new(round),
                    mode: Mode::Static,
                },
            );
        }
        Ok(Arc::new(Self {
            identity,
            peer,
            plan,
            data_routes,
            state: Mutex::new(state),
        }))
    }
    pub(crate) fn initial(&self) -> Result<Vec<Arc<ProvisionedRound>>> {
        let state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
        Ok(state
            .entries
            .values()
            .filter(|e| matches!(e.mode, Mode::Static))
            .map(|e| e.round.clone())
            .collect())
    }
    pub(crate) fn lookup(&self, id: Uuid) -> Result<Arc<ProvisionedRound>> {
        let state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
        let entry = state
            .entries
            .get(&id)
            .context("unknown local setup round")?;
        let eligible = match entry.mode {
            Mode::Static => true,
            Mode::Active(scope, _) => {
                !state.closed && state.session.as_ref().is_some_and(|s| s.scope == scope)
            }
            _ => false,
        };
        ensure!(eligible, "local round is not activated on this connection");
        Ok(entry.round.clone())
    }
    pub(crate) fn source(&self, id: Uuid) -> Result<Arc<ProvisionedRound>> {
        let entry = self.lookup(id)?;
        ensure!(
            entry.role == RoleFile::Source,
            "round is not a locally approved source round"
        );
        Ok(entry)
    }
    pub(crate) fn sources(&self) -> Result<Vec<Arc<ProvisionedRound>>> {
        let state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
        Ok(state
            .entries
            .values()
            .filter(|e| {
                e.round.role == RoleFile::Source
                    && match e.mode {
                        Mode::Static => true,
                        Mode::Active(scope, LocalRoundActivation::SourceSelectable) => {
                            !state.closed
                                && state.session.as_ref().is_some_and(|s| s.scope == scope)
                        }
                        _ => false,
                    }
            })
            .map(|e| e.round.clone())
            .collect())
    }
    pub(crate) fn recovery(&self, id: Uuid) -> Option<super::setup_config::RecoveryPlan> {
        self.lookup(id).ok()?.recovery.clone()
    }
    pub(crate) fn local(&self, round: &ProvisionedRound) -> Result<LocalSetupApproval> {
        let now = system_now()?;
        ensure!(
            now >= round.proposal.grant().issued_at_ms
                && now < round.proposal.grant().expires_at_ms,
            "local setup time outside fixed grant lease"
        );
        Ok(LocalSetupApproval {
            identity: self.identity.clone(),
            proposal: round.proposal.clone(),
            peer: ConfiguredSetupPeer {
                device: self.peer.device.clone(),
                fingerprint: self.peer.fingerprint.clone(),
                slot: self.peer.slot,
                profile: self.peer.profile,
            },
            now: Arc::new(system_now),
        })
    }
    /// Called while the Runtime registry admission guard is held.
    pub(crate) fn bind(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        scope: Uuid,
        origin: &str,
    ) -> Result<(LocalRoundSession, mpsc::Receiver<LocalActivation>)> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
        ensure!(state.session.is_none(), "local round scope is still active");
        let dynamic = state.entries.values().any(|e| e.round.dynamic);
        if state.closed {
            // A file-only provision historically may be reused by a NEW Runtime.
            // Any dynamic history remains permanently owned by its old Runtime.
            ensure!(
                !dynamic
                    && state.runtime.as_ref().is_some_and(|old| {
                        !old.upgrade().is_some_and(|r| Arc::ptr_eq(&r, runtime))
                    }),
                "local round scope is stopped"
            );
            state.closed = false;
        }
        if let Some(owner) = &state.runtime
            && dynamic
        {
            ensure!(
                owner.upgrade().is_some_and(|r| Arc::ptr_eq(&r, runtime)),
                "dynamic rounds belong to another Runtime"
            );
        }
        let origin = crate::transport::relay_url(origin)?.to_string();
        let (commands, receiver) = mpsc::channel(COMMANDS);
        let (stop, _) = watch::channel(false);
        state.runtime = Some(Arc::downgrade(runtime));
        state.session = Some(Session {
            scope,
            origin,
            commands,
            stop,
        });
        Ok((
            LocalRoundSession {
                registry: self.clone(),
                scope,
            },
            receiver,
        ))
    }
    /// Runtime holds registry -> real filesystem gate for this entire method.
    /// The clock is a NEW job's explicit initial local approval. Existing jobs
    /// cannot be replaced/reanchored, even after cancellation or disconnect.
    pub(crate) fn approve(
        self: &Arc<Self>,
        runtime: &Arc<Runtime>,
        id: Uuid,
        role: RoleFile,
        proposal: ValidatedGrant,
        clock: ApprovedLocalClock,
        #[cfg(any(windows, target_os = "linux"))] directory: Option<
            Arc<super::directory_apply::DirectoryRoundBinding>,
        >,
    ) -> Result<LocalRoundAdmission> {
        ensure!(!id.is_nil(), "nil local round id");
        ensure!(
            self.data_routes
                && proposal.lease_profile() == LeaseProfile::SingleOwner
                && self.peer.profile == LeaseProfile::SingleOwner
                && proposal.job().route.relay_permitted(),
            "fresh native rounds require single-owner relay DATA configuration"
        );
        let plan = self
            .plan
            .as_ref()
            .context("native round needs a local transfer plan")?;
        ensure!(
            role != RoleFile::Source || plan.mcp(),
            "native source needs the existing MCP task attachment"
        );
        if role == RoleFile::Target {
            #[cfg(any(windows, target_os = "linux"))]
            ensure!(
                plan.host_db().is_some(),
                "native target needs a local host database"
            );
            #[cfg(not(any(windows, target_os = "linux")))]
            anyhow::bail!("native target unsupported on this platform");
            #[cfg(target_os = "linux")]
            ensure!(
                plan.linux_anonymous_stage() || plan.retained_checkpoint_bytes().is_some(),
                "fresh Linux target requires explicit stage mode"
            );
            if let Some(root) = plan.create_parents_below() {
                super::target_directories::validate_scope(
                    root,
                    std::path::Path::new(&proposal.job().destination_path),
                )?;
            }
        }
        clock.validate_grant(&proposal)?;
        let (scope, origin, sender, stopped) = {
            let state = self
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
            ensure!(
                !state.closed
                    && state
                        .runtime
                        .as_ref()
                        .and_then(Weak::upgrade)
                        .is_some_and(|r| Arc::ptr_eq(&r, runtime)),
                "local round belongs to another or stopped Runtime"
            );
            ensure!(
                !state.entries.values().any(|e| e.round.recovery.is_some()),
                "dynamic fresh rounds cannot enter a recovery provision"
            );
            let session = state
                .session
                .as_ref()
                .context("no live local setup connection")?;
            (
                session.scope,
                session.origin.clone(),
                session.commands.clone(),
                session.stop.subscribe(),
            )
        };
        let round = Arc::new(ProvisionedRound {
            id,
            role,
            proposal,
            recovery: None,
            clock: Some(Arc::new(clock)),
            dynamic: true,
            #[cfg(any(windows, target_os = "linux"))]
            directory,
        });
        let local = self.local(&round)?;
        validate_local(runtime, &local, role, &origin)?;
        let permit = sender
            .try_reserve()
            .context("local activation queue unavailable")?;
        let (reply, result) = oneshot::channel();
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
            ensure!(
                !state.closed && state.session.as_ref().is_some_and(|s| s.scope == scope),
                "local setup connection changed"
            );
            let binding = &round.proposal.grant().binding;
            let job = round.proposal.job().digest()?;
            let grant = round.proposal.digest();
            let epoch = (binding.authorization_id, binding.key_epoch);
            #[cfg(any(windows, target_os = "linux"))]
            let member = round.directory.as_ref().map(|b| b.member());
            #[cfg(not(any(windows, target_os = "linux")))]
            let member: Option<&super::directory_history::Member> = None;
            if member.is_none() {
                ensure!(
                    !state.directory_history.reserves(&job)
                        && state
                            .entries
                            .len()
                            .saturating_sub(state.directory_history.used())
                            < HISTORY,
                    "local round history full or directory job needs parent"
                );
            }
            ensure!(
                !state.entries.contains_key(&id)
                    && !state.jobs.contains(&job)
                    && !state.grants.contains(&grant)
                    && !state.bindings.contains(&epoch),
                "local round id/job/grant/binding spent"
            );
            if let Some(member) = member {
                if let Some(previous) = state.directory_history.previous(member) {
                    let e = state
                        .entries
                        .get(&previous)
                        .context("directory previous local round missing")?;
                    ensure!(
                        matches!(e.mode,Mode::Active(s,_) if s==scope),
                        "directory previous activation failed or scope retired"
                    );
                }
                state.directory_history.admit(member, id, &round.proposal)?;
            }
            state.jobs.insert(job);
            state.grants.insert(grant);
            state.bindings.insert(epoch);
            state.entries.insert(
                id,
                Entry {
                    round: round.clone(),
                    mode: Mode::Pending(scope),
                },
            );
        }
        permit.send(LocalActivation {
            round,
            scope,
            registry: Arc::downgrade(self),
            result: Some(reply),
        });
        Ok(LocalRoundAdmission {
            id,
            result,
            stopped,
        })
    }
    fn pending(
        &self,
        runtime: &Arc<Runtime>,
        scope: Uuid,
        round: &Arc<ProvisionedRound>,
    ) -> Result<String> {
        let state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
        ensure!(
            !state.closed
                && state.session.as_ref().is_some_and(|s| s.scope == scope)
                && state
                    .runtime
                    .as_ref()
                    .and_then(Weak::upgrade)
                    .is_some_and(|r| Arc::ptr_eq(&r, runtime))
                && state
                    .entries
                    .get(&round.id)
                    .is_some_and(|e| Arc::ptr_eq(&e.round, round)
                        && matches!(e.mode,Mode::Pending(s) if s==scope)),
            "local activation is not current/pending"
        );
        Ok(state
            .session
            .as_ref()
            .context("local connection stopped")?
            .origin
            .clone())
    }
    fn activate(
        &self,
        runtime: &Arc<Runtime>,
        scope: Uuid,
        round: &Arc<ProvisionedRound>,
        result: Result<LocalRoundActivation>,
    ) -> Result<LocalRoundActivation> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
        let current = !state.closed
            && state.session.as_ref().is_some_and(|s| s.scope == scope)
            && state
                .runtime
                .as_ref()
                .and_then(Weak::upgrade)
                .is_some_and(|r| Arc::ptr_eq(&r, runtime));
        let entry = state
            .entries
            .get_mut(&round.id)
            .context("local activation absent")?;
        ensure!(
            Arc::ptr_eq(&entry.round, round) && matches!(entry.mode,Mode::Pending(s) if s==scope),
            "local activation changed"
        );
        if !current {
            entry.spend();
            anyhow::bail!("local activation connection stopped");
        }
        match result {
            Ok(value) => {
                let expected = match round.role {
                    RoleFile::Source => LocalRoundActivation::SourceSelectable,
                    RoleFile::Target => LocalRoundActivation::TargetArmed,
                };
                if value != expected {
                    entry.spend();
                    anyhow::bail!("local activation role mismatch");
                }
                entry.mode = Mode::Active(scope, value);
                Ok(value)
            }
            Err(e) => {
                entry.spend();
                Err(e)
            }
        }
    }
    fn reject(&self, scope: Uuid, id: Uuid) {
        if let Ok(mut state) = self.state.lock()
            && let Some(entry) = state.entries.get_mut(&id)
            && matches!(entry.mode,Mode::Pending(s) if s==scope)
        {
            entry.spend();
        }
    }
    fn end_session(&self, scope: Uuid) {
        if let Ok(mut state) = self.state.lock()
            && state.session.as_ref().is_some_and(|s| s.scope == scope)
        {
            if let Some(s) = state.session.take() {
                let _ = s.stop.send(true);
            }
            for entry in state.entries.values_mut() {
                if matches!(entry.mode,Mode::Pending(s)|Mode::Active(s,_) if s==scope) {
                    entry.spend();
                }
            }
        }
    }
    pub(crate) fn stop_admission(&self) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?;
        state.closed = true;
        if let Some(s) = state.session.take() {
            let _ = s.stop.send(true);
        }
        for entry in state.entries.values_mut() {
            if entry.round.dynamic {
                entry.spend();
            }
        }
        Ok(())
    }
    pub(crate) fn has_session(&self) -> Result<bool> {
        Ok(self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("local round registry poisoned"))?
            .session
            .is_some())
    }
}
fn system_now() -> Result<u64> {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )
    .context("local clock overflow")
}
fn validate_local(
    runtime: &Runtime,
    local: &LocalSetupApproval,
    role: RoleFile,
    origin: &str,
) -> Result<()> {
    let direction = match role {
        RoleFile::Source => Direction::SourceToTarget,
        RoleFile::Target => Direction::TargetToSource,
    };
    let public = local.identity.load_identity()?.public();
    let peers = local.identity.peers()?;
    let peer = peers
        .iter()
        .find(|p| p.device() == local.peer.device)
        .context("local round peer not enrolled")?;
    let endpoint: PeerEndpoint = local
        .identity
        .endpoints_for(&local.peer.device)?
        .into_iter()
        .find(|e| e.slot() == local.peer.slot)
        .context("local round endpoint missing")?;
    ensure!(
        crate::transport::relay_url(endpoint.url())?.as_str() == origin,
        "local round endpoint differs from current connection"
    );
    super::setup_lease::trust_current(super::setup_lease::TrustCheck {
        runtime,
        local,
        role: direction,
        endpoint: &endpoint,
        local_public: public,
        peer_public: peer.public_key(),
    })
}

#[cfg(test)]
#[path = "local_round_tests.rs"]
pub(crate) mod tests;
