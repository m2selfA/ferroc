//! Endpoint-local plan selection bound into the EXISTING setup/lease path.
//! No MCP approval operation or directory scope reset is introduced here.
#[path = "directory_source_run.rs"]
mod source_run;
use super::*;
use crate::fleet::{
    file_mtime::{FileMtime, FileMtimePolicy},
    job::ValidatedGrant,
    local_rounds::LocalRoundAdmission,
    setup_config::RoleFile,
    setup_lease::ApprovedLocalClock,
    sync_plan::PlannedFile,
};
pub use source_run::DirectorySourceRun;
use std::sync::Weak;
use uuid::Uuid;
struct LocalRoot {
    runtime: Weak<Runtime>,
    gate: Arc<Mutex<()>>,
    plan_id: String,
    role: Direction,
    anchors: Arc<Vec<Anchor>>,
    created_dirs: Option<Arc<BTreeMap<PathBuf, String>>>,
    allow_replace: bool,
}
impl LocalRoot {
    fn borrowed<'r>(&self, runtime: &'r Runtime) -> Result<ApprovedDirectory<'r>> {
        let owner = self.runtime.upgrade().context("directory Runtime gone")?;
        ensure!(
            std::ptr::eq(owner.as_ref(), runtime),
            "directory binding belongs to another Runtime"
        );
        Ok(ApprovedDirectory {
            runtime,
            gate: self.gate.clone(),
            plan_id: self.plan_id.clone(),
            role: self.role,
            anchors: self.anchors.clone(),
            created_dirs: self.created_dirs.clone(),
            allow_replace: self.allow_replace,
        })
    }
}
/// One native operator-approved endpoint. Its selected index advances only on
/// actual enqueue; every attempt is one-shot and errors terminally close it.
/// No Clone/Deserialize. The peer's independently approved endpoint is required
/// by the ordinary setup double signature, not inferred from this local owner.
pub struct DirectoryEndpoint {
    root: Arc<LocalRoot>,
    review: Arc<ReviewPlan>,
    plan: SyncPlan,
    membership: Arc<crate::fleet::directory_history::Parent>,
    next: usize,
    faulted: bool,
    selected: Option<Arc<DirectoryRoundBinding>>,
    file_mtime: Option<FileMtimePolicy>,
    task_scope: Option<crate::fleet::transfer_tasks::DirectoryTaskScope>,
}
impl ApprovedDirectory<'_> {
    pub fn into_endpoint(
        self,
        runtime: &Arc<Runtime>,
        review: Arc<ReviewPlan>,
        template: &SyncTemplate<'_>,
    ) -> Result<DirectoryEndpoint> {
        self.into_catalog_endpoint(runtime, review, template, false)
    }

    pub(crate) fn into_catalog_endpoint(
        self,
        runtime: &Arc<Runtime>,
        review: Arc<ReviewPlan>,
        template: &SyncTemplate<'_>,
        allow_directories: bool,
    ) -> Result<DirectoryEndpoint> {
        ensure!(
            std::ptr::eq(self.runtime, runtime.as_ref()) && self.plan_id == review.id(),
            "directory endpoint Runtime/plan mismatch"
        );
        eligible(&review)?;
        ensure!(
            !template.fleet_id.is_nil()
                && !template.transfer_id.is_nil()
                && template.deadline_ms > 0,
            "invalid directory endpoint identity/deadline"
        );
        ensure!(
            template.source_root == review.source.descriptor.root
                && template.target_root == review.target.descriptor.root
                && template.source_device
                    == super::super::protocol::device_digest(&review.source.descriptor.device_id)?
                && template.target_device
                    == super::super::protocol::device_digest(&review.target.descriptor.device_id)?,
            "directory endpoint template mismatch"
        );
        let diff = super::super::manifest::diff(
            &review.source.manifest,
            &review.target.manifest,
            super::super::manifest::Comparison::Checksum,
        )?;
        let plan = if review.constraints.allow_replace {
            plan_add_or_replace(
                &review.source.manifest,
                &review.target.manifest,
                &diff,
                template,
            )?
        } else {
            plan_add_only(&review.source.manifest, &diff, template)?
        };
        ensure!(
            allow_directories || plan.directories().is_empty(),
            "directory endpoint missing parent scope"
        );
        ensure!(
            self.allow_replace || !plan.files().iter().any(|f| f.job().overwrite),
            "local replacement approval absent"
        );
        let membership = crate::fleet::directory_history::Parent::new(&self.plan_id, &plan)?;
        Ok(DirectoryEndpoint {
            membership,
            root: Arc::new(LocalRoot {
                runtime: Arc::downgrade(runtime),
                gate: self.gate.clone(),
                plan_id: self.plan_id,
                role: self.role,
                anchors: self.anchors,
                created_dirs: None,
                allow_replace: self.allow_replace,
            }),
            review,
            plan,
            next: 0,
            faulted: false,
            selected: None,
            file_mtime: None,
            task_scope: None,
        })
    }
}
impl DirectoryEndpoint {
    pub fn plan(&self) -> &SyncPlan {
        &self.plan
    }
    pub(crate) fn set_catalog_file_mtime(&mut self, policy: Option<FileMtimePolicy>) {
        self.file_mtime = policy;
    }
    pub fn next_index(&self) -> usize {
        self.next
    }
    pub fn is_closed(&self) -> bool {
        self.faulted
    }
    pub(crate) fn ensure_runtime(&self, runtime: &Arc<Runtime>) -> Result<()> {
        ensure!(
            self.root.runtime.ptr_eq(&Arc::downgrade(runtime)),
            "directory endpoint belongs to another Runtime"
        );
        Ok(())
    }
    pub(crate) fn prepare_catalog_directories(
        &mut self,
        max_directories: usize,
        cancel: &CancelToken,
        check_window: impl FnMut() -> Result<()>,
    ) -> Result<usize> {
        ensure!(
            self.next == 0 && !self.faulted && self.root.created_dirs.is_none(),
            "directory preparation already consumed or closed"
        );
        let runtime = self
            .root
            .runtime
            .upgrade()
            .context("directory Runtime gone")?;
        let root = Arc::get_mut(&mut self.root).context("directory root is already shared")?;
        let created = root.borrowed(&runtime)?.create_exact_directories(
            &self.review,
            max_directories,
            cancel,
            check_window,
        )?;
        ensure!(
            created.len() == self.plan.directories().len(),
            "directory plan changed during preparation"
        );
        let count = created.len();
        root.created_dirs = Some(Arc::new(created));
        Ok(count)
    }
    pub(in crate::fleet) fn finish_directory_mtime(
        &self,
        policy: FileMtimePolicy,
        mut check_window: impl FnMut() -> Result<()>,
    ) -> Result<usize> {
        ensure!(
            self.root.role == Direction::TargetToSource
                && !self.faulted
                && self.next == self.plan.files().len(),
            "cannot finalize directory time before target drain"
        );
        let runtime = self
            .root
            .runtime
            .upgrade()
            .context("directory Runtime gone")?;
        let local = self.root.borrowed(&runtime)?;
        let _life = runtime.fleet_source_guard()?;
        let _gate = self
            .root
            .gate
            .lock()
            .map_err(|_| anyhow::anyhow!("directory gate poisoned"))?;
        let cancel = CancelToken::new();
        let mut check = || {
            local.check_root_under_gate(&cancel)?;
            check_window()
        };
        check()?;
        let planned = self.plan.directories();
        if planned.is_empty() {
            return Ok(0);
        }
        let created = self
            .root
            .created_dirs
            .as_ref()
            .context("created directories not prepared")?;
        ensure!(
            created.len() == planned.len(),
            "created directory set changed"
        );
        let root = Path::new(&self.review.target.descriptor.root);
        // Descendants first. Only directories in the original creation plan are touched.
        for relative in planned.iter().rev() {
            let path = root.join(relative);
            let expected = created
                .get(&path)
                .context("created directory identity missing")?;
            let mtime = super::super::directory_catalog::selected_directory_time(
                &self.review,
                relative,
                policy,
            )?;
            super::super::target_directories::set_leaf_mtime(
                &runtime.policy,
                root,
                &path,
                expected,
                mtime,
                &mut check,
            )?;
        }
        check()?;
        Ok(planned.len())
    }
    pub(crate) fn abort_selected(&mut self) {
        self.faulted = true;
        self.membership.stop();
        if let Some(scope) = &self.task_scope {
            scope.stop();
        }
        if let Some(binding) = self.selected.take() {
            binding.close();
        }
    }
    /// Explicit LOCAL selection of the exact next proposal. Existing local round,
    /// task, setup and routing limits are unchanged. No implicit retry on error.
    pub fn admit_next(
        &mut self,
        id: Uuid,
        proposal: ValidatedGrant,
        clock: ApprovedLocalClock,
    ) -> Result<LocalRoundAdmission> {
        ensure!(!self.faulted, "directory endpoint is closed");
        ensure!(
            self.root.role != Direction::TargetToSource
                || self.plan.directories().is_empty()
                || self.root.created_dirs.is_some(),
            "target directories have not been prepared"
        );
        self.faulted = true;
        let runtime = self
            .root
            .runtime
            .upgrade()
            .context("directory Runtime gone")?;
        let file = self
            .plan
            .files()
            .get(self.next)
            .context("directory endpoint has no pending file")?;
        ensure!(
            proposal.job() == file.job(),
            "directory proposal is not exact next planned job"
        );
        let local = self.root.borrowed(&runtime)?;
        let observed = local.inspect(&self.review, file, &CancelToken::new())?;
        let mtime = self
            .file_mtime
            .map(|policy| {
                let Some(EntryKind::File { mtime_ns, .. }) =
                    self.review.source.manifest.get(&file.path)
                else {
                    anyhow::bail!("reviewed mtime has no source file");
                };
                if self.root.role == Direction::SourceToTarget {
                    FileMtime::exact(*mtime_ns)
                        .verify(
                            &observed
                                .as_ref()
                                .context("reviewed source file missing")?
                                ._file,
                        )
                        .context("approved source mtime changed")?;
                    Ok(FileMtime::exact(*mtime_ns))
                } else {
                    policy.select(*mtime_ns)
                }
            })
            .transpose()?;
        let expected_id = observed.as_ref().map(|o| o.id.clone());
        let source_guard = if self.root.role == Direction::SourceToTarget {
            observed
        } else {
            None
        };
        let binding = Arc::new(DirectoryRoundBinding {
            root: Arc::downgrade(&self.root),
            review: self.review.clone(),
            file: file.clone(),
            grant_digest: proposal.digest(),
            member: self.membership.select(self.next, id, &proposal)?,
            expected_id,
            mtime,
            task_scope: self.task_scope.clone(),
            life: Mutex::new(BindingLife {
                closed: false,
                source_guard,
                root_guard: Some(self.root.clone()),
            }),
        });
        let role = if self.root.role == Direction::SourceToTarget {
            RoleFile::Source
        } else {
            RoleFile::Target
        };
        let admitted = runtime.approve_fleet_round_checked(
            id,
            role,
            proposal,
            clock,
            Some(binding.clone()),
        )?;
        self.selected = Some(binding);
        self.next += 1;
        self.faulted = false;
        Ok(admitted)
    }
}
/// Private attachment made by a real local plan approval, never from a wire DTO.
/// Source original FD is retained through setup/handoff; target retains only the
/// object-id/read condition so the normal publisher can rename the target.
pub(crate) struct DirectoryRoundBinding {
    root: Weak<LocalRoot>,
    review: Arc<ReviewPlan>,
    file: PlannedFile,
    grant_digest: [u8; 32],
    member: crate::fleet::directory_history::Member,
    expected_id: Option<String>,
    mtime: Option<FileMtime>,
    task_scope: Option<crate::fleet::transfer_tasks::DirectoryTaskScope>,
    life: Mutex<BindingLife>,
}
struct BindingLife {
    root_guard: Option<Arc<LocalRoot>>,
    closed: bool,
    source_guard: Option<ObservedFile>,
}
impl DirectoryRoundBinding {
    pub(crate) fn member(&self) -> &crate::fleet::directory_history::Member {
        &self.member
    }
    pub(crate) fn task_scope(&self) -> Option<&crate::fleet::transfer_tasks::DirectoryTaskScope> {
        self.task_scope.as_ref()
    }
    pub(crate) fn target_mtime(&self) -> Option<FileMtime> {
        self.mtime
    }
    pub(crate) fn close(&self) {
        let mut state = self
            .life
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.closed = true;
        state.source_guard.take();
        state.root_guard.take();
    }
    pub(crate) fn check_under_gate(
        &self,
        runtime: &Runtime,
        proposal: &ValidatedGrant,
        role: RoleFile,
    ) -> Result<()> {
        let mut state = self
            .life
            .lock()
            .map_err(|_| anyhow::anyhow!("directory binding poisoned"))?;
        ensure!(!state.closed, "directory round binding closed");
        let result = (|| {
            let root = self
                .root
                .upgrade()
                .context("directory root owner released")?;
            let direction = if role == RoleFile::Source {
                Direction::SourceToTarget
            } else {
                Direction::TargetToSource
            };
            ensure!(
                direction == root.role
                    && proposal.digest() == self.grant_digest
                    && proposal.job() == self.file.job(),
                "directory round grant/role mismatch"
            );
            let local = root.borrowed(runtime)?;
            let observed =
                local.inspect_under_gate(&self.review, &self.file, &CancelToken::new())?;
            ensure!(
                observed.as_ref().map(|o| o.id.as_str()) == self.expected_id.as_deref(),
                "directory selected object changed"
            );
            if role == RoleFile::Source
                && let Some(mtime) = self.mtime
            {
                mtime
                    .verify(
                        &observed
                            .as_ref()
                            .context("reviewed source file missing")?
                            ._file,
                    )
                    .context("approved source mtime changed")?;
            }
            Ok(())
        })();
        if result.is_err() {
            state.closed = true;
            state.source_guard.take();
            state.root_guard.take();
        }
        result
    }
    pub(crate) fn check(
        &self,
        runtime: &Runtime,
        proposal: &ValidatedGrant,
        role: RoleFile,
    ) -> Result<()> {
        let result = (|| {
            let _life = runtime.fleet_source_guard()?;
            let root = self
                .root
                .upgrade()
                .context("directory root owner released")?;
            let _gate = root
                .gate
                .lock()
                .map_err(|_| anyhow::anyhow!("directory gate poisoned"))?;
            self.check_under_gate(runtime, proposal, role)
        })();
        if result.is_err() {
            self.close();
        }
        result
    }
    pub(crate) fn matches_source(
        &self,
        runtime: &Runtime,
        source: &super::super::source_file::SourceFile<'_>,
    ) -> Result<()> {
        let mut state = self
            .life
            .lock()
            .map_err(|_| anyhow::anyhow!("directory binding poisoned"))?;
        let result = (|| {
            let root = self.root.upgrade().context("directory root released")?;
            ensure!(
                !state.closed
                    && root.role == Direction::SourceToTarget
                    && source.directory_binding(
                        runtime,
                        self.file.job(),
                        self.expected_id
                            .as_deref()
                            .context("source object missing")?
                    ),
                "directory source handoff changed original object"
            );
            if let Some(mtime) = self.mtime {
                mtime
                    .verify(
                        &state
                            .source_guard
                            .as_ref()
                            .context("original source file missing")?
                            ._file,
                    )
                    .context("approved source mtime changed at handoff")?;
            }
            Ok(())
        })();
        state.closed = true;
        state.source_guard.take();
        state.root_guard.take();
        result
    }
}
#[cfg(test)]
#[path = "directory_endpoint_tests.rs"]
mod tests;
