use crate::{
    config::{Policy, integer, string},
    process::{Processes, pid},
    protocol::{ToolDefinition, ToolResult},
    search::Searches,
};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub struct Runtime {
    pub policy: Policy,
    pub processes: Processes,
    pub searches: Searches,
    transfers: crate::transfer::Transfers,
    history: Mutex<VecDeque<Value>>,
    started: Instant,
    // Serialize filesystem mutations, preventing edits from racing other calls in this process.
    fs_gate: Arc<Mutex<()>>,
    #[cfg(feature = "fleet-core")]
    fleet_hosts: Arc<Mutex<crate::fleet::host::HostRegistration>>,
}
impl Runtime {
    /// Explicit NATIVE operator action. Imported plan JSON is never authority.
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    pub fn approve_fleet_directory_apply<'r>(
        &'r self,
        plan: &crate::fleet::directory_plan::ReviewPlan,
        role: crate::fleet::protocol::Direction,
        approval: crate::fleet::directory_apply::ApplyApproval,
        cancel: &crate::fleet::sync_exec::CancelToken,
    ) -> Result<crate::fleet::directory_apply::ApprovedDirectory<'r>> {
        crate::fleet::directory_apply::approve(
            self,
            self.fs_gate.clone(),
            plan,
            role,
            approval,
            cancel,
        )
    }

    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    pub(crate) fn precheck_directory_offer(
        &self,
        store: &crate::fleet::identity::IdentityStore,
        grant: &crate::fleet::job::ValidatedGrant,
        peer: crate::fleet::setup::SetupPeer<'_>,
        offer: &crate::fleet::setup::SetupOffer,
    ) -> Result<()> {
        let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
        crate::fleet::setup::precheck_target_offer(
            self,
            self.fs_gate.clone(),
            store,
            grant,
            peer,
            offer,
            now,
        )
    }

    /// Local root aliases are the ONLY directories exposed by directory_scan.
    /// No remote root selection or dynamic configuration mutation.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_directory(
        self: &Arc<Self>,
        config: crate::fleet::directory_service::DirectoryConfig,
    ) -> Result<()> {
        let mut state = self.fleet_source_guard()?;
        ensure!(
            state.directory.is_none(),
            "Runtime already has directory scans"
        );
        state.directory = Some(crate::fleet::directory_service::DirectoryService::open(
            self, config,
        )?);
        Ok(())
    }

    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            processes: Processes::default(),
            searches: Searches::default(),
            transfers: crate::transfer::Transfers::default(),
            history: Mutex::new(VecDeque::new()),
            started: Instant::now(),
            fs_gate: Arc::new(Mutex::new(())),
            #[cfg(feature = "fleet-core")]
            fleet_hosts: Arc::new(Mutex::new(crate::fleet::host::HostRegistration::default())),
        }
    }
    /// Explicit LOCAL task attachment. It shares this Runtime's lifecycle, not
    /// a network/enrollment backend or enabled MCP catalog. One registry only.
    /// Trusted workers must not call shutdown on their own owning Runtime.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_tasks(
        &self,
        capacity: usize,
    ) -> Result<crate::fleet::transfer_tasks::TransferTasks> {
        let mut state = self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?;
        ensure!(!state.stopped, "Runtime fleet lifecycle stopped");
        ensure!(self.policy.allow_transfers, "transfers disabled");
        ensure!(
            state.history_mcp.is_none(),
            "Runtime has query-only history MCP"
        );
        ensure!(state.tasks.is_none(), "Runtime already has fleet tasks");
        let tasks = crate::fleet::transfer_tasks::TransferTasks::new(capacity)?;
        state.tasks = Some(tasks.clone());
        Ok(tasks)
    }
    /// Shared local task id space; terminal history remains readable after stop.
    /// A returned clone cannot reopen a registry that has been shut down.
    #[cfg(feature = "fleet-core")]
    pub fn fleet_tasks(&self) -> Result<Option<crate::fleet::transfer_tasks::TransferTasks>> {
        Ok(self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?
            .tasks
            .clone())
    }
    /// Explicit LOCAL MCP transfer surface over preapproved source rounds.
    /// Default stock agent does not attach it; no remote caller can mint grants.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_mcp(
        self: &Arc<Self>,
        provision: std::sync::Arc<crate::fleet::setup_config::SetupProvision>,
        capacity: usize,
    ) -> Result<()> {
        self.attach_fleet_tasks(provision, capacity, false)
    }

    /// Internal task attachment for a local directory-source session.
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    pub fn open_fleet_directory_source(
        self: &Arc<Self>,
        provision: Arc<crate::fleet::setup_config::SetupProvision>,
    ) -> Result<()> {
        self.attach_fleet_tasks(provision, 8, true)
    }

    #[cfg(feature = "fleet-core")]
    fn attach_fleet_tasks(
        self: &Arc<Self>,
        provision: Arc<crate::fleet::setup_config::SetupProvision>,
        capacity: usize,
        directory_source: bool,
    ) -> Result<()> {
        let mut state = self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?;
        ensure!(!state.stopped, "Runtime fleet lifecycle stopped");
        ensure!(self.policy.allow_transfers, "transfers disabled");
        ensure!(
            state.history_mcp.is_none(),
            "Runtime already has history MCP"
        );
        ensure!(state.mcp.is_none(), "Runtime already has fleet MCP");
        ensure!(state.tasks.is_none(), "Runtime already has fleet tasks");
        // Keep the short attachment cut through construction: shutdown cannot
        // win between validation and installing an untracked task table.
        let mcp = crate::fleet::mcp_transfer::McpTransfer::open(
            self,
            provision,
            capacity,
            directory_source,
        )?;
        state.tasks = Some(mcp.task_table());
        state.mcp = Some(mcp);
        Ok(())
    }
    /// Shared local MCP transfer surface; None for the stock agent.
    #[cfg(feature = "fleet-core")]
    pub(crate) fn fleet_mcp(
        &self,
    ) -> Result<Option<std::sync::Arc<crate::fleet::mcp_transfer::McpTransfer>>> {
        Ok(self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?
            .mcp
            .clone())
    }
    /// Explicit local-only history operation. Configuration supplies authority;
    /// no query is started by attachment or catalog/readback.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_history_mcp(
        self: &Arc<Self>,
        provision: Arc<crate::fleet::setup_config::SetupProvision>,
        credentials: Arc<crate::transport::Credentials>,
    ) -> Result<()> {
        let mut state = self.fleet_history_guard()?;
        ensure!(
            state.history_mcp.is_none(),
            "Runtime already has history MCP"
        );
        ensure!(
            state.mcp.is_none()
                && state.tasks.is_none()
                && !state.attached
                && state.setup.upgrade().is_none(),
            "history MCP requires a query-only Runtime"
        );
        let history = crate::fleet::history_mcp::HistoryMcp::open(self, provision, credentials)?;
        state.history_mcp = Some(history);
        Ok(())
    }
    #[cfg(feature = "fleet-core")]
    pub(crate) fn fleet_history_mcp(
        &self,
    ) -> Result<Option<Arc<crate::fleet::history_mcp::HistoryMcp>>> {
        Ok(self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?
            .history_mcp
            .clone())
    }

    /// Explicit configured agent setup scope. Stock agent/CLI/MCP do not call
    /// this. Replacing a scope requires the old one to be closed AND drained.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_setup(
        self: &Arc<Self>,
        device: &str,
        capacity: usize,
    ) -> Result<(
        crate::fleet::setup_agent::SetupBackend,
        crate::fleet::setup_agent::SetupOutbox,
    )> {
        let mut state = self.fleet_source_guard()?;
        if let Some(previous) = state.setup.upgrade() {
            ensure!(previous.retired()?, "Runtime setup scope still live");
        }
        let (backend, outbox) = crate::fleet::setup_agent::SetupBackend::create(
            Arc::downgrade(self),
            device,
            capacity,
        )?;
        state.setup = backend.control();
        Ok((backend, outbox))
    }
    /// Current/latest scope; terminal history may remain readable after stop.
    #[cfg(feature = "fleet-core")]
    pub fn fleet_setup(&self) -> Result<Option<crate::fleet::setup_agent::SetupBackend>> {
        Ok(self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?
            .setup
            .upgrade()
            .map(crate::fleet::setup_agent::SetupBackend::from_control))
    }

    /// Native LOCAL admission into this Runtime's current configured connection.
    /// The caller independently approves the exact NEW job and its initial clock.
    /// No request/wire DTO can invoke this method, and no target consent is inferred.
    #[cfg(feature = "fleet-core")]
    pub fn approve_fleet_fresh_round(
        self: &Arc<Self>,
        id: uuid::Uuid,
        role: crate::fleet::setup_config::RoleFile,
        proposal: crate::fleet::job::ValidatedGrant,
        clock: crate::fleet::setup_lease::ApprovedLocalClock,
    ) -> Result<crate::fleet::local_rounds::LocalRoundAdmission> {
        self.approve_fleet_round_checked(
            id,
            role,
            proposal,
            clock,
            #[cfg(any(windows, target_os = "linux"))]
            None,
        )
    }
    #[cfg(feature = "fleet-core")]
    pub(crate) fn approve_fleet_round_checked(
        self: &Arc<Self>,
        id: uuid::Uuid,
        role: crate::fleet::setup_config::RoleFile,
        proposal: crate::fleet::job::ValidatedGrant,
        clock: crate::fleet::setup_lease::ApprovedLocalClock,
        #[cfg(any(windows, target_os = "linux"))] directory: Option<
            Arc<crate::fleet::directory_apply::DirectoryRoundBinding>,
        >,
    ) -> Result<crate::fleet::local_rounds::LocalRoundAdmission> {
        let state = self.fleet_source_guard()?;
        let rounds = state
            .local_rounds
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("no current configured setup connection"))?;
        if role == crate::fleet::setup_config::RoleFile::Source {
            ensure!(
                state
                    .mcp
                    .as_ref()
                    .is_some_and(|m| Arc::ptr_eq(&m.rounds, &rounds)),
                "native source needs this Runtime's same MCP round registry"
            );
            state
                .mcp
                .as_ref()
                .expect("checked MCP attachment")
                .check_native_source_admission(&proposal, {
                    #[cfg(any(windows, target_os = "linux"))]
                    {
                        directory.as_ref().and_then(|d| d.task_scope())
                    }
                    #[cfg(not(any(windows, target_os = "linux")))]
                    {
                        None
                    }
                })?;
        }
        let _gate = self
            .fs_gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(binding) = &directory {
            binding.check_under_gate(self, &proposal, role)?;
        }
        rounds.approve(
            self,
            id,
            role,
            proposal,
            clock,
            #[cfg(any(windows, target_os = "linux"))]
            directory,
        )
    }
    #[cfg(feature = "fleet-core")]
    pub(crate) fn bind_fleet_local_rounds(
        self: &Arc<Self>,
        provision: &crate::fleet::setup_config::SetupProvision,
        scope: uuid::Uuid,
        origin: &str,
    ) -> Result<(
        crate::fleet::local_rounds::LocalRoundSession,
        tokio::sync::mpsc::Receiver<crate::fleet::local_rounds::LocalActivation>,
    )> {
        let mut state = self.fleet_source_guard()?;
        let rounds = provision.local_round_registry();
        if let Some(mcp) = &state.mcp {
            ensure!(
                Arc::ptr_eq(&mcp.rounds, &rounds),
                "setup and MCP use different local round registries"
            );
        }
        if let Some(previous) = state.local_rounds.upgrade()
            && !Arc::ptr_eq(&previous, &rounds)
        {
            ensure!(
                !previous.has_session()?,
                "previous local round scope still active"
            );
        }
        let session = rounds.bind(self, scope, origin)?;
        state.local_rounds = Arc::downgrade(&rounds);
        Ok(session)
    }

    #[cfg(feature = "fleet-core")]
    pub(crate) fn check_fleet_local_activation(
        self: &Arc<Self>,
        command: &crate::fleet::local_rounds::LocalActivation,
    ) -> Result<crate::fleet::setup_agent::LocalSetupApproval> {
        let _cut = self.fleet_source_guard()?;
        let _gate = self
            .fs_gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        command.check_under_gate(self)
    }
    #[cfg(feature = "fleet-core")]
    pub(crate) fn finish_fleet_local_activation(
        self: &Arc<Self>,
        command: &crate::fleet::local_rounds::LocalActivation,
        result: Result<crate::fleet::local_rounds::LocalRoundActivation>,
    ) -> Result<crate::fleet::local_rounds::LocalRoundActivation> {
        let _cut = self.fleet_source_guard()?;
        let _gate = self
            .fs_gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        command.finish_under_gate(self, result)
    }

    /// Consume this round's proof using an independently approved LOCAL anchor.
    /// No remote time import, route/File/DB capability or persistence.
    #[cfg(feature = "fleet-core")]
    pub fn authenticate_fleet_setup(
        self: &Arc<Self>,
        prepared: crate::fleet::setup::PreparedSetup,
        local: crate::fleet::setup_agent::LocalSetupApproval,
        role: crate::fleet::protocol::Direction,
        anchor: crate::fleet::lease::TrustedTimeAnchor,
    ) -> Result<crate::fleet::setup_lease::SetupLease> {
        crate::fleet::setup_lease::authenticate_local(
            self,
            self.fs_gate.clone(),
            prepared,
            local,
            role,
            anchor,
        )
    }

    /// Explicit LOCAL resume approval + actual setup ephemeral, checked under
    /// this Runtime's registry/gate. Crypto-only owner; no route/File/DB handoff.
    #[cfg(feature = "fleet-core")]
    pub fn authenticate_fleet_resume_setup(
        self: &Arc<Self>,
        prepared: crate::fleet::setup::PreparedSetup,
        approval: crate::fleet::setup_resume::LocalResumeSetupApproval,
        anchor: crate::fleet::lease::TrustedTimeAnchor,
    ) -> Result<crate::fleet::setup_resume::ResumeSetupLease> {
        crate::fleet::setup_resume::authenticate_local(
            self,
            self.fs_gate.clone(),
            prepared,
            approval,
            anchor,
        )
    }

    /// Explicit local policy + peer approval for one signing role. No remote
    /// consent/time service or publication capability; not exposed as MCP.
    #[cfg(feature = "fleet-core")]
    pub fn approve_fleet_grant(
        &self,
        store: &crate::fleet::identity::IdentityStore,
        request: crate::fleet::issuance::LocalApprovalRequest<'_>,
        now_ms: u64,
    ) -> Result<crate::fleet::issuance::SignedLocalGrant> {
        crate::fleet::issuance::approve_local(self, self.fs_gate.clone(), store, request, now_ms)
    }
    /// Explicit local resume-condition signing under the same registry/gate and
    /// current identity/pin/endpoint checks as ordinary grant approval. It does
    /// NOT install records, establish source coverage or reopen a target stage.
    #[cfg(feature = "fleet-core")]
    pub fn approve_fleet_resume(
        &self,
        store: &crate::fleet::identity::IdentityStore,
        request: crate::fleet::issuance::LocalApprovalRequest<'_>,
        condition: &crate::fleet::resume_condition::ResumeProposal,
        now_ms: u64,
    ) -> Result<crate::fleet::issuance::SignedLocalResume> {
        crate::fleet::issuance::approve_resume_local(
            self,
            self.fs_gate.clone(),
            store,
            request,
            condition,
            now_ms,
        )
    }
    /// Explicit native query-only scope. No DATA lease, new tool or implicit
    /// network capability. It may observe old jobs with transfers disabled.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_history_queries(
        self: &Arc<Self>,
        identity: Arc<crate::fleet::identity::IdentityStore>,
        peer: crate::fleet::history_query::HistoryQueryPeer,
    ) -> Result<crate::fleet::history_query::HistoryQueryScope> {
        let mut state = self.fleet_history_guard()?;
        if let Some(old) = state.history_queries.upgrade() {
            ensure!(old.retired()?, "previous history query scope still active");
        }
        let _gate = self
            .fs_gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        let scope = crate::fleet::history_query::HistoryQueryScope::create(
            self,
            self.fs_gate.clone(),
            identity,
            peer,
        )?;
        state.history_queries = scope.control();
        Ok(scope)
    }

    /// Explicit native adapter for an already approved query scope. Stock
    /// agent/relay/MCP do not install or advertise this connection backend.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_history_backend(
        self: &Arc<Self>,
        scope: crate::fleet::history_query::HistoryQueryScope,
    ) -> Result<(
        crate::fleet::history_query_backend::HistoryQueryBackend,
        crate::fleet::history_query_backend::HistoryQueryOutbox,
    )> {
        let mut state = self.fleet_history_guard()?;
        let actual = state
            .history_queries
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("history query scope not registered"))?;
        let selected = scope
            .control()
            .upgrade()
            .ok_or_else(|| anyhow::anyhow!("history query scope gone"))?;
        ensure!(
            Arc::ptr_eq(&actual, &selected),
            "history backend scope is not this Runtime's original attachment"
        );
        if let Some(previous) = state.history_backend.upgrade() {
            ensure!(previous.retired()?, "previous history backend not drained");
        }
        let (backend, outbox) =
            crate::fleet::history_query_backend::HistoryQueryBackend::create(self, scope)?;
        state.history_backend = backend.control();
        Ok((backend, outbox))
    }

    /// Candidate one-shot setup; only the local source identity/ephemeral is held.
    #[cfg(feature = "fleet-core")]
    pub fn begin_fleet_setup<'a>(
        &'a self,
        store: &'a crate::fleet::identity::IdentityStore,
        proposal: &crate::fleet::job::ValidatedGrant,
        peer: crate::fleet::setup::SetupPeer<'a>,
        now_ms: u64,
    ) -> Result<(
        crate::fleet::setup::PendingSource<'a>,
        crate::fleet::setup::SetupOffer,
    )> {
        crate::fleet::setup::begin_source(self, self.fs_gate.clone(), store, proposal, peer, now_ms)
    }
    /// The expected proposal/profile are LOCAL decisions, not taken from the offer.
    #[cfg(feature = "fleet-core")]
    pub fn accept_fleet_setup<'a>(
        &'a self,
        store: &'a crate::fleet::identity::IdentityStore,
        expected: &crate::fleet::job::ValidatedGrant,
        peer: crate::fleet::setup::SetupPeer<'a>,
        offer: crate::fleet::setup::SetupOffer,
        now_ms: u64,
    ) -> Result<(
        crate::fleet::setup::PendingTarget<'a>,
        crate::fleet::setup::SetupResponse,
    )> {
        crate::fleet::setup::accept_target(
            self,
            self.fs_gate.clone(),
            store,
            expected,
            peer,
            offer,
            now_ms,
        )
    }
    /// Candidate P1 source IO. Reads ONLY the path bound to a fresh Source lease.
    /// Not a network/CLI/MCP entry point, scanner, durable sender or resume API.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_source(
        &self,
        records: crate::fleet::lease::LeasedRecords,
    ) -> Result<crate::fleet::source_file::SourceFile<'_>> {
        crate::fleet::source_file::SourceFile::open(self, records, self.fs_gate.clone())
    }
    /// LOCAL original-File continuation. Consumes the fresh BOTH-proof Source
    /// owner, rehashes the actual approved prefix under registry/gate/lease checks,
    /// and keeps its real SHA state/cursor. Not network/window negotiation,
    /// source-journal recovery, stable current bytes or target publication.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_resume_source(
        &self,
        owner: crate::fleet::resume_lease::ResumeLease,
        max_prefix_bytes: u64,
    ) -> Result<crate::fleet::source_file::SourceFile<'_>> {
        crate::fleet::source_file::SourceFile::open_resume(
            self,
            owner,
            self.fs_gate.clone(),
            max_prefix_bytes,
        )
    }

    /// Windows/Linux LOCAL bounded tree read under this Runtime's current policy.
    /// No remote manifest authority, snapshot, publication or network capability.
    #[cfg(feature = "fleet-core")]
    pub fn scan_fleet_manifest(
        &self,
        root: &std::path::Path,
        limits: crate::fleet::manifest_scan::ScanLimits,
        cancel: &crate::fleet::sync_exec::CancelToken,
    ) -> Result<crate::fleet::manifest_scan::ManifestObservation> {
        self.scan_fleet_manifest_with_rules(
            root,
            limits,
            &crate::fleet::manifest_view::ScanRules::default(),
            cancel,
        )
    }
    /// Explicit exact-subtree filtering; same read-only policy/gate/lifecycle.
    /// Excluded descendants are never opened; inspected parent names still count.
    #[cfg(feature = "fleet-core")]
    pub fn scan_fleet_manifest_with_rules(
        &self,
        root: &std::path::Path,
        limits: crate::fleet::manifest_scan::ScanLimits,
        rules: &crate::fleet::manifest_view::ScanRules,
        cancel: &crate::fleet::sync_exec::CancelToken,
    ) -> Result<crate::fleet::manifest_scan::ManifestObservation> {
        crate::fleet::manifest_scan::observe(
            self,
            self.fs_gate.clone(),
            root,
            limits,
            cancel,
            rules,
        )
    }
    /// LOCAL read-only preflight of add-only plan destinations (Windows/Linux).
    /// Never creates a directory/file and never publishes; not a grant/reservation.
    #[cfg(feature = "fleet-core")]
    pub fn preflight_fleet_target(
        &self,
        root: &std::path::Path,
        plan: &crate::fleet::sync_plan::SyncPlan,
        limits: crate::fleet::target_preflight::PreflightLimits,
        cancel: &crate::fleet::sync_exec::CancelToken,
    ) -> Result<crate::fleet::target_preflight::TargetPreflight> {
        crate::fleet::target_preflight::preflight(
            self,
            self.fs_gate.clone(),
            root,
            plan,
            limits,
            cancel,
        )
    }
    #[cfg(all(test, any(windows, target_os = "linux"), feature = "fleet-core"))]
    pub(crate) fn preflight_fleet_target_for_test(
        &self,
        root: &std::path::Path,
        plan: &crate::fleet::sync_plan::SyncPlan,
        limits: crate::fleet::target_preflight::PreflightLimits,
        cancel: &crate::fleet::sync_exec::CancelToken,
        hook: impl FnMut(crate::fleet::target_preflight::PreflightEvent<'_>) -> Result<()>,
    ) -> Result<crate::fleet::target_preflight::TargetPreflight> {
        crate::fleet::target_preflight::preflight_with(
            self,
            &self.fs_gate,
            root,
            plan,
            limits,
            cancel,
            hook,
        )
    }
    #[cfg(all(test, windows, feature = "fleet-core"))]
    pub(crate) fn scan_fleet_manifest_for_test(
        &self,
        root: &std::path::Path,
        limits: crate::fleet::manifest_scan::ScanLimits,
        cancel: &crate::fleet::sync_exec::CancelToken,
        hook: impl FnMut(crate::fleet::manifest_scan::ScanEvent<'_>) -> Result<()>,
    ) -> Result<crate::fleet::manifest_scan::ManifestObservation> {
        crate::fleet::manifest_scan::observe_with(self, &self.fs_gate, root, limits, cancel, hook)
    }
    // Same registry -> filesystem-gate order as host construction. Holding this
    // guard through one synchronous source operation makes shutdown wait for
    // that accepted operation, not idle SourceFile owners. No DB lock is taken.
    #[cfg(feature = "fleet-core")]
    pub(crate) fn fleet_source_guard(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, crate::fleet::host::HostRegistration>> {
        let state = self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?;
        ensure!(!state.stopped, "Runtime fleet lifecycle stopped");
        ensure!(self.policy.allow_transfers, "transfers disabled");
        ensure!(
            state.history_mcp.is_none(),
            "Runtime has query-only history MCP"
        );
        Ok(state)
    }
    // Query-only native approval has its own explicit opt-in. Reusing the
    // transfer guard would incorrectly block read-only history when DATA is off.
    #[cfg(feature = "fleet-core")]
    pub(crate) fn fleet_history_guard(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, crate::fleet::host::HostRegistration>> {
        let state = self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?;
        ensure!(!state.stopped, "Runtime fleet lifecycle stopped");
        Ok(state)
    }

    /// Explicit experimental LOCAL host attachment, default paused. Configured
    /// target pumps invoke it; the borrow pins this Runtime/policy lifetime and
    /// the host reuses the actual filesystem gate; callers cannot substitute one.
    #[cfg(feature = "fleet-core")]
    pub fn open_fleet_host(
        &self,
        path: &std::path::Path,
        limits: crate::fleet::inventory::InventoryLimits,
    ) -> Result<crate::fleet::host::FleetHost<'_>> {
        crate::fleet::host::FleetHost::open(self, path, self.fs_gate.clone(), limits)
    }
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    pub(crate) fn open_directory_host(
        &self,
        scope: Arc<crate::fleet::directory_scope::DirectoryScopeFence>,
        limits: crate::fleet::inventory::InventoryLimits,
    ) -> Result<crate::fleet::host::FleetHost<'_>> {
        crate::fleet::host::FleetHost::open_directory(self, self.fs_gate.clone(), limits, scope)
    }
    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    pub(crate) fn plan_directory_capacity(
        &self,
        args: &crate::fleet::directory_capacity::CapacityArgs,
    ) -> Result<crate::fleet::directory_capacity::CapacityPlan> {
        let review = args.review()?;
        let used = self.observe_directory_capacity(&self.policy.roots, args, &review)?;
        crate::fleet::directory_capacity::build(
            &review,
            &args.partition,
            used.rows,
            args.batch_files,
        )
    }

    #[cfg(all(feature = "fleet-core", any(windows, target_os = "linux")))]
    pub(crate) fn observe_directory_capacity(
        &self,
        roots: &[std::path::PathBuf],
        args: &crate::fleet::directory_capacity::CapacityArgs,
        review: &crate::fleet::directory_plan::ReviewPlan,
    ) -> Result<crate::fleet::directory_capacity::CapacityObservation> {
        let _registration = self.fleet_host_claim()?;
        let _gate = self
            .fs_gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        ensure!(
            roots.iter().all(|p| self.policy.roots.contains(p)),
            "capacity roots must be explicitly allowed"
        );
        let mut policy = self.policy.clone();
        policy.roots = roots.to_vec();
        crate::fleet::directory_capacity::observe(&policy, args, review)
    }
    /// Internal CLI diagnostic mode: existing DB only; no host/schema setup.
    #[cfg(feature = "fleet-core")]
    pub(crate) fn plan_fleet_disposal(
        &self,
        path: &std::path::Path,
        roots: &[std::path::PathBuf],
    ) -> Result<Value> {
        let _registration = self.fleet_host_claim()?;
        let _gate = self
            .fs_gate
            .lock()
            .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
        crate::fleet::disposal_plan::observe(&self.policy, path, roots)
    }

    #[cfg(feature = "fleet-core")]
    pub(crate) fn fleet_host_claim(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, crate::fleet::host::HostRegistration>> {
        let state = self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?;
        ensure!(!state.stopped, "Runtime fleet lifecycle stopped");
        ensure!(
            state.history_mcp.is_none(),
            "Runtime has query-only history MCP"
        );
        ensure!(!state.attached, "Runtime already has a fleet host");
        Ok(state)
    }
    #[cfg(feature = "fleet-core")]
    pub(crate) fn fleet_host_detach(&self) {
        let mut state = self
            .fleet_hosts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.attached = false;
        state.control = std::sync::Weak::new();
    }
    /// Terminally stop host admission and drain accepted operations, including
    /// a construction accepted before shutdown. Does not delete data or close
    /// an externally held host DB: close()/Drop keeps that explicit ownership.
    /// Runtime::shutdown invokes this too and fails fast on a failed drain.
    #[cfg(feature = "fleet-core")]
    pub async fn shutdown_fleet_host(&self) -> Result<()> {
        let registry = self.fleet_hosts.clone();
        // Registry -> short host/task control locks only. Never hold registry,
        // fs_gate or a database across await. Accepted construction completes
        // before this cut; no new source/host/task attachment can pass it.
        let (tasks, setup, control, queries, history_backend, history_mcp) =
            tokio::task::spawn_blocking(move || {
                let mut state = registry
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?;
                state.stopped = true;
                let tasks = state.tasks.clone();
                let control = state.control.upgrade();
                let setup = state.setup.upgrade();
                let queries = state.history_queries.upgrade();
                let history_backend = state.history_backend.upgrade();
                let history_mcp = state.history_mcp.clone();
                // Attempt all stops even if one control is poisoned. This phase
                // signals task cancellation before any asynchronous drain, so a
                // dropped shutdown observer cannot reopen admission or strand work.
                let directory_stop = state.directory.as_ref().map(|d| d.stop()).transpose();
                let history_mcp_stop = history_mcp.as_ref().map(|m| m.stop_admission()).transpose();
                let history_stop = history_backend
                    .as_ref()
                    .map(|b| b.stop_admission())
                    .transpose();
                let queries_stop = queries.as_ref().map(|q| q.stop_admission()).transpose();
                let host_stop = control.as_ref().map(|c| c.stop_admission()).transpose();
                let task_stop = tasks.as_ref().map(|t| t.stop_admission()).transpose();
                let setup_stop = setup.as_ref().map(|s| s.stop_admission()).transpose();
                let rounds_stop = state
                    .local_rounds
                    .upgrade()
                    .map(|r| r.stop_admission())
                    .transpose();
                host_stop?;
                task_stop?;
                setup_stop?;
                rounds_stop?;
                queries_stop?;
                history_stop?;
                history_mcp_stop?;
                directory_stop?;
                Ok::<_, anyhow::Error>((
                    tasks,
                    setup,
                    control,
                    queries,
                    history_backend,
                    history_mcp,
                ))
            })
            .await??;
        // A task can own an idle receiver/candidate. Drop that future FIRST,
        // otherwise waiting on the host Operation here would deadlock.
        if let Some(setup) = setup {
            setup.drain().await?;
        }
        if let Some(tasks) = tasks {
            tasks.shutdown().await?;
        }
        if let Some(history) = history_mcp {
            history.drain().await?;
        }
        if let Some(backend) = history_backend {
            backend.drain().await?;
        }
        if let Some(queries) = queries {
            tokio::task::spawn_blocking(move || queries.stop_and_drain()).await??;
        }
        if let Some(control) = control {
            tokio::task::spawn_blocking(move || control.stop_and_drain()).await??;
        }
        Ok(())
    }

    pub async fn call(&self, tool: &str, args: Value) -> ToolResult {
        if tool.len() > 128 {
            return ToolResult::error("tool name exceeds 128 bytes");
        }
        let result = self.dispatch(tool, args).await;
        let error = result.is_err();
        let mut history = self.history.lock().expect("history lock");
        if history.len() == 1000 {
            history.pop_front();
        }
        history.push_back(json!({"toolName":tool,"isError":error,"unixMs":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()}));
        match result {
            Ok(v) => ToolResult::json(v),
            Err(e) => ToolResult::error(e),
        }
    }
    async fn dispatch(&self, tool: &str, args: Value) -> Result<Value> {
        ensure!(args.is_object(), "tool arguments must be an object");
        match tool {
            "get_config" => Ok(self.policy.describe()),
            "set_config_value" => bail!(
                "security policy is local-only; restart ferroc with explicit CLI options (remote mutation disabled)"
            ),
            "get_usage_stats" => Ok(
                json!({"retainedCalls":self.history.lock().expect("history lock").len(),"uptimeSeconds":self.started.elapsed().as_secs(),"telemetryEnabled":false}),
            ),
            "get_recent_tool_calls" => {
                ensure!(
                    args.get("since").is_none(),
                    "since filtering is not implemented; use toolName and maxResults"
                );
                let n = integer(&args, "maxResults", 50, 1, 1000)? as usize;
                let tool = args
                    .get("toolName")
                    .map(|_| string(&args, "toolName"))
                    .transpose()?;
                let h = self.history.lock().expect("history lock");
                Ok(json!(
                    h.iter()
                        .rev()
                        .filter(|v| tool.is_none_or(|t| v["toolName"] == t))
                        .take(n)
                        .collect::<Vec<_>>()
                ))
            }
            "start_process" => {
                ensure!(
                    self.policy.allow_shell,
                    "shell disabled; trusted operators must opt in with --allow-shell (not sandboxed)"
                );
                self.processes.start(&args, &self.policy.roots[0]).await
            }
            "read_process_output" => self.processes.read(pid(&args)?, &args).await,
            "interact_with_process" => self.processes.interact(pid(&args)?, &args).await,
            "force_terminate" | "kill_process" => self.processes.kill(pid(&args)?).await,
            "list_sessions" | "list_processes" => self.processes.list().await,
            "prepare_file_transfer" | "send_file_transfer" | "receive_file_transfer" => {
                self.transfers
                    .call(&self.policy, tool, args, self.fs_gate.clone())
                    .await
            }
            "start_search" => self.searches.start(self.policy.clone(), args),
            "get_more_search_results" => self.searches.results(&args),
            "stop_search" => self.searches.stop(&args),
            "list_searches" => Ok(self.searches.list()),
            "read_file"
            | "read_multiple_files"
            | "write_file"
            | "edit_block"
            | "create_directory"
            | "move_file"
            | "list_directory"
            | "get_file_info" => {
                let policy = self.policy.clone();
                let tool = tool.to_owned();
                let gate = self.fs_gate.clone();
                tokio::task::spawn_blocking(move || {
                    let _lock = gate.lock().expect("filesystem gate");
                    crate::files::call(&policy, &tool, &args)
                })
                .await?
            }
            #[cfg(feature = "fleet-core")]
            "directory_scan" => {
                let directory = self
                    .fleet_hosts
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?
                    .directory
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("directory scans are not enabled locally"))?;
                directory.call(args).await
            }
            #[cfg(feature = "fleet-core")]
            "transfer_reconcile" => {
                let history = self.fleet_history_mcp()?.ok_or_else(|| {
                    anyhow::anyhow!("history reconciliation is not enabled locally")
                })?;
                history.call(args).await
            }
            #[cfg(feature = "fleet-core")]
            "send_file" | "sync_dir" | "transfer_get" | "transfer_cancel" => {
                let mcp = self.fleet_mcp()?.ok_or_else(|| {
                    anyhow::anyhow!("fleet transfer tools are not enabled locally")
                })?;
                match tool {
                    "send_file" => {
                        let has_round = args.get("roundId").is_some();
                        let has_explicit = [
                            "sourceDeviceId",
                            "targetDeviceId",
                            "sourcePath",
                            "destinationPath",
                            "idempotencyKey",
                        ]
                        .iter()
                        .any(|key| args.get(*key).is_some());
                        ensure!(
                            !(has_round && has_explicit),
                            "send_file requires either roundId or explicit request fields, not both"
                        );
                        let id = if has_round {
                            let round = uuid::Uuid::parse_str(string(&args, "roundId")?)?;
                            let budget = integer(&args, "timeoutMs", 300_000, 1, 300_000)? as u64;
                            mcp.send_file(round, std::time::Duration::from_millis(budget))?
                        } else {
                            let request: crate::fleet::mcp_transfer::TransferRequest =
                                serde_json::from_value(args.clone())?;
                            mcp.send_file_request(request)?
                        };
                        Ok(json!({"taskId": id, "status": "queued"}))
                    }
                    "sync_dir" => {
                        let values = args
                            .get("rounds")
                            .and_then(Value::as_array)
                            .ok_or_else(|| anyhow::anyhow!("rounds must be an array"))?;
                        let mut rounds = Vec::with_capacity(values.len());
                        for value in values {
                            rounds.push(uuid::Uuid::parse_str(
                                value
                                    .as_str()
                                    .ok_or_else(|| anyhow::anyhow!("round id must be a string"))?,
                            )?);
                        }
                        let budget = integer(&args, "timeoutMs", 300_000, 1, 300_000)? as u64;
                        let ids =
                            mcp.sync_dir(&rounds, std::time::Duration::from_millis(budget))?;
                        Ok(json!({"taskIds": ids, "status": "queued"}))
                    }
                    "transfer_get" => {
                        if args.get("historyRequestId").is_some() {
                            ensure!(
                                args.as_object().is_some_and(|values| values.len() == 1),
                                "historyRequestId must be the only transfer_get argument"
                            );
                            let request_id =
                                uuid::Uuid::parse_str(string(&args, "historyRequestId")?)?;
                            let report = tokio::task::spawn_blocking(move || {
                                mcp.read_remote_history_report(request_id)
                            })
                            .await??;
                            return Ok(json!({
                                "observationScope": "sourceRemoteHistory",
                                "requestId": request_id,
                                "report": report,
                            }));
                        }
                        let has_task_id = args.get("taskId").is_some();
                        let has_job_keys =
                            args.get("transferId").is_some() || args.get("fileId").is_some();
                        ensure!(
                            has_task_id ^ has_job_keys,
                            "transfer_get requires taskId or transferId+fileId"
                        );
                        let snapshot = if has_task_id {
                            let id = uuid::Uuid::parse_str(string(&args, "taskId")?)?;
                            mcp.get(id)?
                        } else {
                            ensure!(
                                args.get("transferId").is_some() && args.get("fileId").is_some(),
                                "transfer_get requires both transferId and fileId"
                            );
                            let transfer_id = uuid::Uuid::parse_str(string(&args, "transferId")?)?;
                            let file_id = uuid::Uuid::parse_str(string(&args, "fileId")?)?;
                            mcp.get_by_job(transfer_id, file_id)?
                        };
                        Ok(serde_json::to_value(snapshot)?)
                    }
                    "transfer_cancel" => {
                        // Exactly one of taskId / roundId / rounds. A round id
                        // also withdraws a waiter that never received its owner,
                        // so a cancelled round cannot start DATA later.
                        ensure!(
                            ["taskId", "roundId", "rounds"]
                                .iter()
                                .filter(|key| args.get(**key).is_some())
                                .count()
                                == 1,
                            "transfer_cancel needs exactly one of taskId, roundId or rounds"
                        );
                        if args.get("taskId").is_some() {
                            let raw = string(&args, "taskId")?;
                            let id = uuid::Uuid::parse_str(raw)?;
                            return Ok(json!({"cancelled": mcp.cancel(id)?}));
                        }
                        if args.get("roundId").is_some() {
                            let raw = string(&args, "roundId")?;
                            let round = uuid::Uuid::parse_str(raw)?;
                            return Ok(json!({"cancelled": mcp.cancel_round(round)?}));
                        }
                        let values =
                            args.get("rounds")
                                .and_then(Value::as_array)
                                .ok_or_else(|| {
                                    anyhow::anyhow!(
                                        "transfer_cancel needs taskId, roundId or rounds"
                                    )
                                })?;
                        ensure!(
                            (1..=8).contains(&values.len()),
                            "cancel batch needs 1..=8 rounds"
                        );
                        let mut rounds = Vec::with_capacity(values.len());
                        for value in values {
                            rounds.push(uuid::Uuid::parse_str(
                                value
                                    .as_str()
                                    .ok_or_else(|| anyhow::anyhow!("round id must be a string"))?,
                            )?);
                        }
                        Ok(json!({"cancelled": mcp.cancel_batch(&rounds)?}))
                    }
                    _ => unreachable!(),
                }
            }
            _ => bail!("unknown or not implemented tool: {tool}"),
        }
    }
    #[cfg(all(test, feature = "fleet-core"))]
    pub(crate) fn test_fleet_registration(
        &self,
    ) -> Arc<Mutex<crate::fleet::host::HostRegistration>> {
        self.fleet_hosts.clone()
    }
    #[cfg(test)]
    pub(crate) fn test_fs_gate(&self) -> Arc<Mutex<()>> {
        self.fs_gate.clone()
    }
    pub async fn shutdown(&self) {
        #[cfg(feature = "fleet-core")]
        self.shutdown_fleet_host()
            .await
            .expect("fleet host shutdown failed; cannot report drained");
        self.transfers.shutdown();
        self.searches.shutdown();
        self.processes.shutdown().await;
    }
}

fn prop(t: &str) -> Value {
    json!({"type":t})
}
fn def(name: &str, description: &str, properties: Value, required: &[&str]) -> ToolDefinition {
    ToolDefinition {
        name: name.to_owned(),
        description: description.to_owned(),
        input_schema: json!({"type":"object","properties":properties,"required":required}),
    }
}
impl Runtime {
    /// Local catalog: the four fleet transfer tools appear ONLY when this
    /// Runtime has an explicitly attached local MCP transfer surface.
    #[cfg(feature = "fleet-core")]
    pub fn tools_for(&self) -> Result<Vec<ToolDefinition>> {
        let mut base = tools();
        if self
            .fleet_hosts
            .lock()
            .map_err(|_| anyhow::anyhow!("Runtime fleet registration poisoned"))?
            .directory
            .is_some()
        {
            base.push(crate::fleet::directory_service::tool());
        }
        if self.fleet_mcp()?.is_some() {
            base.extend(crate::fleet::mcp_transfer::tool_definitions());
        }
        if self.fleet_history_mcp()?.is_some() {
            base.push(crate::fleet::history_mcp::tool_definition());
        }
        Ok(base)
    }
}

pub fn tools() -> Vec<ToolDefinition> {
    let s = prop("string");
    let n = prop("integer");
    let b = prop("boolean");
    vec![
        def(
            "get_config",
            "Inspect immutable local policy. No telemetry.",
            json!({}),
            &[],
        ),
        def(
            "get_usage_stats",
            "Inspect in-memory counters (retained history only).",
            json!({}),
            &[],
        ),
        def(
            "get_recent_tool_calls",
            "Recent call metadata only; no arguments or outputs retained.",
            json!({"maxResults":n,"toolName":s}),
            &[],
        ),
        def(
            "read_file",
            "Read local UTF-8 text up to 8 MiB. Absolute path required. Offset is zero-based; negative offset is tail. No URL/PDF/Office support.",
            json!({"path":s,"offset":n,"length":n,"isUrl":b}),
            &["path"],
        ),
        def(
            "read_multiple_files",
            "Read at most 32 local UTF-8 files, aggregate 8 MiB limit.",
            json!({"paths":{"type":"array","items":s,"maxItems":32}}),
            &["paths"],
        ),
        def(
            "write_file",
            "Write UTF-8 text; mode rewrite or append. Parent directory must exist.",
            json!({"path":s,"content":s,"mode":{"type":"string","enum":["rewrite","append"]}}),
            &["path", "content"],
        ),
        def(
            "edit_block",
            "Exact text replacement only. Match count must equal expected_replacements or file is unchanged. No fuzzy matching or Office formats.",
            json!({"file_path":s,"old_string":s,"new_string":s,"expected_replacements":n}),
            &["file_path", "old_string", "new_string"],
        ),
        def(
            "create_directory",
            "Create allowed directory and parents.",
            json!({"path":s}),
            &["path"],
        ),
        def(
            "move_file",
            "Rename within allowed roots; refuses overwrite. Not cross-volume copy.",
            json!({"source":s,"destination":s}),
            &["source", "destination"],
        ),
        def(
            "list_directory",
            "List allowed tree, depth 1..10, no symlink traversal, at most 10000 entries.",
            json!({"path":s,"depth":n}),
            &["path"],
        ),
        def(
            "get_file_info",
            "Basic file metadata only, no document introspection.",
            json!({"path":s}),
            &["path"],
        ),
        def(
            "start_process",
            "Start shell process only when operator enabled --allow-shell. Shell has full OS user permissions, NOT restricted by allowedDirectories. timeout_ms (0..30000) is observation time, NOT a kill deadline. Pipes, not PTY; output bounded to 1 MiB.",
            json!({"command":s,"timeout_ms":n,"shell":s}),
            &["command", "timeout_ms"],
        ),
        def(
            "read_process_output",
            "Read agent-owned process output. offset=0 consumes unread snapshot; nonzero offset is line snapshot/tail. timeout_ms only waits. No prompt detection.",
            json!({"pid":n,"timeout_ms":n,"offset":n,"length":n}),
            &["pid"],
        ),
        def(
            "interact_with_process",
            "Send input plus newline to an agent-owned process stdin (pipes, not PTY).",
            json!({"pid":n,"input":s,"timeout_ms":n}),
            &["pid", "input"],
        ),
        def(
            "force_terminate",
            "Kill live agent-owned shell tree. Does not target arbitrary host PIDs.",
            json!({"pid":n}),
            &["pid"],
        ),
        def(
            "kill_process",
            "Kill live agent-owned shell tree only, NOT arbitrary host processes.",
            json!({"pid":n}),
            &["pid"],
        ),
        def(
            "list_sessions",
            "List retained agent-owned process sessions only.",
            json!({}),
            &[],
        ),
        def(
            "list_processes",
            "List agent-owned process sessions only, NOT all OS processes.",
            json!({}),
            &[],
        ),
        def(
            "prepare_file_transfer",
            "Prepare an in-memory one-use X25519 receive key (60..7200s). Enabled by default; local --no-transfers disables it.",
            json!({"ttlSeconds":n}),
            &[],
        ),
        def(
            "send_file_transfer",
            "Encrypt a regular file (max 99 MB) as BRCX1 and upload ciphertext to tmpfiles.org; enabled by default; local --no-transfers disables it. No provider deletion guarantee; provider sees size/timing.",
            json!({"sourcePath":s,"recipientPublicKey":s,"expireSeconds":n}),
            &["sourcePath", "recipientPublicKey"],
        ),
        def(
            "receive_file_transfer",
            "Receive BRCX1 from validated tmpfiles.org HTTPS only. Verify AES-GCM/size/SHA256 before atomic destination commit; successful receive consumes in-memory key. No sender-identity authentication. Enabled by default; local --no-transfers disables it.",
            json!({"receiveId":s,"transferToken":s,"destinationPath":s,"overwrite":b}),
            &["receiveId", "transferToken", "destinationPath"],
        ),
        def(
            "start_search",
            "Start bounded background filename regex or UTF-8 content search. No symlink traversal. Read status/errors/truncation with get_more_search_results. 64 retained sessions maximum.",
            json!({"path":s,"pattern":s,"searchType":{"type":"string","enum":["files","content"]},"filePattern":s,"ignoreCase":b,"literalSearch":b,"includeHidden":b,"maxResults":n,"contextLines":n,"timeout_ms":n,"earlyTermination":b}),
            &["path", "pattern"],
        ),
        def(
            "get_more_search_results",
            "Read search snapshot with offset/length. Negative offset reads tail.",
            json!({"sessionId":s,"offset":n,"length":n}),
            &["sessionId"],
        ),
        def(
            "stop_search",
            "Request cooperative cancellation; done may become true later.",
            json!({"sessionId":s}),
            &["sessionId"],
        ),
        def(
            "list_searches",
            "List retained search session status.",
            json!({}),
            &[],
        ),
    ]
}
