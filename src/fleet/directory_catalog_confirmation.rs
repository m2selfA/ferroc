use super::DirectoryCatalog;
use crate::fleet::{
    directory_apply::{ApplyApproval, DirectoryEndpoint, DirectorySourceRun},
    lease::ClockSample,
    local_rounds::LocalRoundAdmission,
    protocol::Direction,
    setup_lease::ApprovedLocalClock,
    sync_exec::CancelToken,
    sync_run::{RunLedger, RunState, RunStatus},
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;

/// Explicit caller-approved values. A parsed catalog never creates one.
pub struct CatalogConfirmation {
    pub catalog_id: String,
    pub fleet_id: Uuid,
    pub clock_uncertainty_ms: u64,
    pub directory: ApplyApproval,
    pub file_mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
    pub directory_mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
    /// Independent target-only limit; absent means no directory creation.
    pub max_directories: Option<usize>,
}

struct Selection {
    catalog: DirectoryCatalog,
    clock: ApprovedLocalClock,
    last: ClockSample,
}
impl Selection {
    fn check_time(&mut self) -> Result<()> {
        let now = ClockSample::now();
        let opts = self.catalog.options();
        self.clock.anchor()?.check_catalog_window(
            self.last,
            now,
            opts.issued_at_ms,
            opts.deadline_ms,
        )?;
        self.last = now;
        Ok(())
    }
}

/// One locally confirmed catalog on the original Runtime's source task table.
pub struct ConfirmedDirectorySource {
    selected: Selection,
    run: DirectorySourceRun,
}
impl ConfirmedDirectorySource {
    /// Number of planned directories; a source cannot attest their creation.
    pub fn planned_directories(&self) -> usize {
        self.selected.catalog.plan().directories().len()
    }

    pub fn ledger(&self) -> &RunLedger {
        self.run.ledger()
    }

    /// Drives one fixed member. Target readiness and relay approval must still
    /// come from their respective local owners.
    pub async fn run_next(&mut self, cancel: &CancelToken) -> Result<RunStatus> {
        let status = self.ledger().status();
        if status.state != RunState::Running {
            return Ok(status);
        }
        if !cancel.is_cancelled()
            && let Err(error) = self.selected.check_time()
        {
            return self
                .run
                .reject_next(&format!("directory catalog clock: {error:#}"));
        }
        let (id, grant) = self.selected.catalog.member(status.settled)?;
        self.run
            .run_next(
                id,
                grant,
                self.selected.clock.same_catalog_anchor(),
                Duration::from_millis(self.selected.catalog.options().task_timeout_ms),
                cancel,
            )
            .await
    }
}

/// A locally confirmed target; not constructible from socket messages.
pub struct ConfirmedDirectoryTarget {
    selected: Selection,
    endpoint: DirectoryEndpoint,
    pending_directories: Option<usize>,
    pending_directory_mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
    partition: Option<LocalPartition>,
    scope: Option<Arc<crate::fleet::directory_scope::DirectoryScopeFence>>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalPartition {
    namespace: PathBuf,
    name: String,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LocalConfirmationFile {
    version: u16,
    catalog: PathBuf,
    catalog_id: String,
    fleet_id: Uuid,
    clock_uncertainty_ms: u64,
    allow_replace: bool,
    max_files: usize,
    max_bytes: u64,
    max_directories: Option<usize>,
    file_mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
    directory_mtime: Option<crate::fleet::file_mtime::FileMtimePolicy>,
    target_partition: Option<LocalPartition>,
}
impl LocalConfirmationFile {
    fn load(
        path: &Path,
        runtime: &Runtime,
        device: &str,
    ) -> Result<(
        DirectoryCatalog,
        CatalogConfirmation,
        Option<LocalPartition>,
    )> {
        ensure!(
            runtime.policy.allow_transfers,
            "directory transfers disabled"
        );
        crate::fleet::fence::local_path(path)?;
        let raw = crate::fleet::setup_config::read_bounded(path)?;
        let f: Self = serde_json::from_slice(&raw)?;
        ensure!(f.version == 1, "unsupported local directory confirmation");
        let catalog = DirectoryCatalog::load(&f.catalog)?;
        Ok((
            catalog,
            CatalogConfirmation {
                catalog_id: f.catalog_id,
                fleet_id: f.fleet_id,
                clock_uncertainty_ms: f.clock_uncertainty_ms,
                max_directories: f.max_directories,
                file_mtime: f.file_mtime,
                directory_mtime: f.directory_mtime,
                directory: ApplyApproval {
                    local_device_id: device.into(),
                    allow_replace: f.allow_replace,
                    max_files: f.max_files,
                    max_bytes: f.max_bytes,
                },
            },
            f.target_partition,
        ))
    }
}
impl ConfirmedDirectorySource {
    pub fn load_local(path: &Path, runtime: &Arc<Runtime>, device: &str) -> Result<Self> {
        let (catalog, decision, partition) = LocalConfirmationFile::load(path, runtime, device)?;
        ensure!(partition.is_none(), "targetPartition is target-only");
        catalog.confirm_source(runtime, decision, &CancelToken::new())
    }

    pub(crate) fn validate_session(
        &self,
        runtime: &Arc<Runtime>,
        provision: &crate::fleet::setup_config::SetupProvision,
        device: &str,
    ) -> Result<()> {
        self.run.ensure_runtime(runtime)?;
        let plan = self.selected.catalog.review();
        ensure!(
            device == plan.constraints.source.device_id,
            "directory source differs from connection device"
        );
        provision.validate_directory_source(
            self.selected.catalog.options().fleet_id,
            device,
            &plan.constraints.target.device_id,
        )
    }

    pub(crate) fn cancel(&mut self) -> Result<RunStatus> {
        self.run.cancel()
    }

    pub(crate) fn connection_lost(&mut self) -> Result<RunStatus> {
        self.run
            .reject_next("directory source session ended; target state may be unknown")
    }
}
impl ConfirmedDirectoryTarget {
    /// Reads an explicit local operator decision. Device comes from credentials.
    pub fn load_local(path: &Path, runtime: &Arc<Runtime>, device: &str) -> Result<Self> {
        let (catalog, decision, partition) = LocalConfirmationFile::load(path, runtime, device)?;
        let mut target = catalog.confirm_target(runtime, decision, &CancelToken::new())?;
        target.partition = partition;
        Ok(target)
    }

    pub(crate) fn bind_stock_partition(
        &mut self,
        runtime: &Runtime,
        provision: &crate::fleet::setup_config::SetupProvision,
    ) -> Result<()> {
        use crate::fleet::directory_scope::{DirectoryNamespace, require_unmanaged_target};
        let review = self.selected.catalog.review();
        let root = Path::new(&review.constraints.target.root);
        let db = provision
            .transfer()
            .and_then(|p| p.host_db())
            .context("directory target database missing")?;
        let parent = db
            .parent()
            .context("directory target database parent missing")?;
        let Some(p) = &self.partition else {
            require_unmanaged_target(root)?;
            require_unmanaged_target(parent)?;
            let plan = self.endpoint.plan();
            for relative in plan.directories() {
                super::super::directory_scope::require_unmanaged_path(
                    &runtime.policy,
                    &root.join(relative),
                )?;
            }
            for file in plan.files() {
                super::super::directory_scope::require_unmanaged_destination(
                    &runtime.policy,
                    &file.job().destination_path,
                )?;
            }
            return Ok(());
        };
        ensure!(
            self.scope.is_none(),
            "directory target partition already bound"
        );
        let data_root = runtime
            .policy
            .resolve(root.to_str().context("directory root not UTF-8")?)?;
        let state_root = runtime.policy.resolve(
            parent
                .to_str()
                .context("directory database parent not UTF-8")?,
        )?;
        ensure!(
            runtime.policy.roots.len() == 2
                && runtime.policy.roots.contains(&data_root)
                && runtime.policy.roots.contains(&state_root),
            "partition target policy requires exactly its target and database directories"
        );
        let ns = DirectoryNamespace::open(&p.namespace)?;
        self.scope = Some(Arc::new(ns.check_partition(&p.name, root, db)?));
        Ok(())
    }

    pub(crate) fn stock_scope(
        &self,
    ) -> Option<Arc<crate::fleet::directory_scope::DirectoryScopeFence>> {
        self.scope.clone()
    }
    /// One target-local preparation, before any setup offer is consumed.
    pub fn prepare_directories(&mut self, cancel: &CancelToken) -> Result<usize> {
        ensure!(!self.endpoint.is_closed(), "directory target closed");
        if let Some(scope) = &self.scope {
            scope.verify()?;
        }
        let Some(max) = self.pending_directories.take() else {
            return Ok(0);
        };
        let result = self
            .endpoint
            .prepare_catalog_directories(max, cancel, || self.selected.check_time());
        if result.is_err() {
            self.endpoint.abort_selected();
        }
        result
    }
    /// Called by the session only after the successful target workers joined.
    pub(crate) fn finish_directory_mtime(
        &mut self,
        mut check_stop: impl FnMut() -> Result<()>,
    ) -> Result<Option<usize>> {
        let Some(policy) = self.pending_directory_mtime.take() else {
            return Ok(None);
        };
        if let Some(scope) = &self.scope {
            scope.verify()?;
        }
        let result = (|| {
            ensure!(
                self.pending_directories.is_none() && self.all_members_selected(),
                "directory mtime cannot precede target preparation"
            );
            self.endpoint.finish_directory_mtime(policy, || {
                check_stop()?;
                self.selected.check_time()
            })
        })();
        if result.is_err() {
            self.endpoint.abort_selected();
        }
        result.map(Some).context("target directory mtime incomplete; earlier directory writes and file receipts may remain")
    }
    pub(crate) fn all_members_selected(&self) -> bool {
        self.endpoint.next_index() == self.endpoint.plan().files().len()
    }

    pub(crate) fn validate_session(
        &self,
        runtime: &Arc<Runtime>,
        provision: &crate::fleet::setup_config::SetupProvision,
        device: &str,
    ) -> Result<()> {
        self.endpoint.ensure_runtime(runtime)?;
        ensure!(
            self.endpoint.next_index() == 0 && !self.endpoint.is_closed(),
            "directory target session needs an unused local confirmation"
        );
        let catalog = &self.selected.catalog;
        let review = catalog.review();
        ensure!(
            device == review.constraints.target.device_id,
            "directory target differs from connection device"
        );
        provision.validate_directory_target(
            catalog.options().fleet_id,
            device,
            &review.constraints.source.device_id,
        )
    }

    pub(crate) fn select_offer(
        &self,
        id: Uuid,
        sender: &str,
    ) -> Result<crate::fleet::job::ValidatedGrant> {
        let catalog = &self.selected.catalog;
        let (next, grant) = catalog.member(self.endpoint.next_index())?;
        ensure!(
            id == next && sender == catalog.review().constraints.source.device_id,
            "directory offer is not the exact next local round and peer"
        );
        Ok(grant)
    }

    /// Local caller observes prior target drain before requesting the next
    /// activation. The returned observer cannot attest peer or file completion.
    pub fn arm_next(&mut self) -> Result<Option<LocalRoundAdmission>> {
        ensure!(!self.endpoint.is_closed(), "directory target closed");
        ensure!(
            self.pending_directories.is_none(),
            "target directories have not been prepared"
        );
        let i = self.endpoint.next_index();
        if i == self.endpoint.plan().files().len() {
            return Ok(None);
        }
        let result = (|| {
            self.selected.check_time()?;
            let (id, grant) = self.selected.catalog.member(i)?;
            self.endpoint
                .admit_next(id, grant, self.selected.clock.same_catalog_anchor())
                .map(Some)
        })();
        if result.is_err() {
            self.endpoint.abort_selected();
        }
        result
    }
}
impl Drop for ConfirmedDirectoryTarget {
    fn drop(&mut self) {
        self.endpoint.abort_selected();
    }
}

impl DirectoryCatalog {
    fn confirm_local(
        self,
        runtime: &Arc<Runtime>,
        role: Direction,
        decision: CatalogConfirmation,
        cancel: &CancelToken,
    ) -> Result<(Selection, DirectoryEndpoint)> {
        let opts = self.options();
        ensure!(
            decision.catalog_id == self.id() && decision.fleet_id == opts.fleet_id,
            "local confirmation differs from reviewed catalog"
        );
        ensure!(
            decision.clock_uncertainty_ms == opts.clock_uncertainty_ms,
            "local clock approval differs from reviewed catalog"
        );
        let clock = ApprovedLocalClock::single_owner_system_clock(decision.clock_uncertainty_ms)?;
        let allow_directories = opts.create_missing_directories;
        let file_mtime = opts.file_mtime;
        ensure!(
            decision.directory_mtime == opts.directory_mtime,
            "local directoryMtime approval differs from reviewed catalog"
        );
        ensure!(
            decision.file_mtime == file_mtime,
            "local fileMtime approval differs from reviewed catalog"
        );
        let mut selected = Selection {
            last: clock.catalog_sample(),
            clock,
            catalog: self,
        };
        selected.check_time()?;
        let review = selected.catalog.review();
        let approved =
            runtime.approve_fleet_directory_apply(&review, role, decision.directory, cancel)?;
        let mut endpoint = approved.into_catalog_endpoint(
            runtime,
            review,
            &selected.catalog.template()?,
            allow_directories,
        )?;
        endpoint.set_catalog_file_mtime(file_mtime);
        selected.check_time()?;
        Ok((selected, endpoint))
    }

    pub fn confirm_source(
        self,
        runtime: &Arc<Runtime>,
        decision: CatalogConfirmation,
        cancel: &CancelToken,
    ) -> Result<ConfirmedDirectorySource> {
        let (selected, endpoint) =
            self.confirm_local(runtime, Direction::SourceToTarget, decision, cancel)?;
        Ok(ConfirmedDirectorySource {
            selected,
            run: DirectorySourceRun::new(endpoint)?,
        })
    }

    pub fn confirm_target(
        self,
        runtime: &Arc<Runtime>,
        decision: CatalogConfirmation,
        cancel: &CancelToken,
    ) -> Result<ConfirmedDirectoryTarget> {
        let count = self.plan().directories().len();
        let pending_directory_mtime = self.options().directory_mtime;
        let max = decision.max_directories.unwrap_or(0);
        ensure!(
            max <= super::super::sync_plan::MAX_PLAN_FILES && count <= max,
            "planned directories require a sufficient local maxDirectories approval"
        );
        let (selected, endpoint) =
            self.confirm_local(runtime, Direction::TargetToSource, decision, cancel)?;
        Ok(ConfirmedDirectoryTarget {
            selected,
            endpoint,
            pending_directories: (count > 0).then_some(max),
            pending_directory_mtime,
            partition: None,
            scope: None,
        })
    }
}
