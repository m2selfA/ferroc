//! Native directory execution core. No MCP decoder, auto-approval or scope reset.
//! A review plan is descriptive; BOTH local reobservations and the ordinary live
//! per-file leases are mandatory. Existing relay/setup/spent capacities remain.
#[path = "directory_creation.rs"]
mod creation;
#[path = "directory_endpoint.rs"]
mod endpoint;
pub(crate) use endpoint::DirectoryRoundBinding;
pub use endpoint::{DirectoryEndpoint, DirectorySourceRun};

use super::{
    directory_observation::ImportedObservation,
    directory_plan::ReviewPlan,
    job::JobSpec,
    manifest::{EntryKind, Manifest},
    manifest_view::ScanRules,
    protocol::Direction,
    source_file::{object_id, open_object},
    sync_exec::{CancelToken, ExecOutcome, PreparedFile, execute_file_cancellable},
    sync_plan::{
        MAX_PLAN_BYTES, MAX_PLAN_FILES, SyncPlan, SyncTemplate, plan_add_only, plan_add_or_replace,
    },
    sync_run::{RetryDisposition, RunLedger, RunStatus},
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
/// Explicit native caller decision, independent of imported plan fields.
pub struct ApplyApproval {
    pub local_device_id: String,
    pub allow_replace: bool,
    pub max_files: usize,
    pub max_bytes: u64,
}
struct Anchor {
    path: PathBuf,
    id: String,
    file: File,
}
/// Holds original local root/ancestor objects. Not a grant, lease, File export,
/// cloneable permission or deserializable approval. Only Runtime constructs it.
/// ```compile_fail
/// fn cannot_clone(a:ferroc::fleet::directory_apply::ApprovedDirectory){let _=a.clone();}
/// ```
/// ```compile_fail
/// let _:ferroc::fleet::directory_apply::ApprovedDirectory=serde_json::from_str("{}").unwrap();
/// ```
pub struct ApprovedDirectory<'r> {
    runtime: &'r Runtime,
    gate: Arc<Mutex<()>>,
    plan_id: String,
    role: Direction,
    anchors: Arc<Vec<Anchor>>,
    created_dirs: Option<Arc<BTreeMap<PathBuf, String>>>,
    allow_replace: bool,
}
fn expected(plan: &ReviewPlan, role: Direction) -> &ImportedObservation {
    if role == Direction::SourceToTarget {
        &plan.source
    } else {
        &plan.target
    }
}
fn anchors(root: &Path) -> Result<Vec<Anchor>> {
    let paths: Vec<_> = root.ancestors().collect();
    ensure!(paths.len() <= 129, "directory ancestor budget");
    paths
        .into_iter()
        .rev()
        .map(|p| {
            let file = open_object(p, true)?;
            let id = object_id(&file, true)?;
            Ok(Anchor {
                path: p.to_owned(),
                id,
                file,
            })
        })
        .collect()
}
fn same_manifest(a: &Manifest, b: &Manifest) -> bool {
    a.entries().eq(b.entries())
}
pub(crate) fn eligible(plan: &ReviewPlan) -> Result<()> {
    ensure!(
        !plan.constraints.quick && plan.details["blocked"] == false,
        "directory apply requires an unblocked checksum plan"
    );
    ensure!(
        plan.details["selectedFiles"]
            .as_u64()
            .context("plan file count")?
            <= MAX_PLAN_FILES as u64,
        "directory apply file cap4096"
    );
    let mut folded = BTreeMap::new();
    for (path, _) in plan
        .source
        .manifest
        .entries()
        .chain(plan.target.manifest.entries())
    {
        for part in path.split('/') {
            super::target_preflight::portable_component(part)?;
        }
        let lower = path.to_ascii_lowercase();
        if let Some(prior) = folded.insert(lower, path) {
            ensure!(prior == path, "directory namespace case collision");
        }
    }
    Ok(())
}
pub(crate) fn approve<'r>(
    runtime: &'r Runtime,
    gate: Arc<Mutex<()>>,
    plan: &ReviewPlan,
    role: Direction,
    approval: ApplyApproval,
    cancel: &CancelToken,
) -> Result<ApprovedDirectory<'r>> {
    eligible(plan)?;
    ensure!(
        approval.max_files <= MAX_PLAN_FILES && approval.max_bytes <= MAX_PLAN_BYTES,
        "local directory limits exceed hard bounds"
    );
    ensure!(
        plan.details["selectedFiles"]
            .as_u64()
            .context("plan count")?
            <= approval.max_files as u64
            && plan.details["diff"]["file_bytes_selected"]
                .as_u64()
                .context("plan bytes")?
                <= approval.max_bytes,
        "plan exceeds local directory approval"
    );
    let local = expected(plan, role);
    ensure!(
        approval.local_device_id == local.descriptor.device_id,
        "local directory device differs from plan"
    );
    let replacing = plan.details["preconditions"]
        .as_array()
        .context("plan preconditions")?
        .iter()
        .any(|p| p["observedTarget"]["kind"] == "file");
    ensure!(
        !replacing || approval.allow_replace,
        "local directory replace not approved"
    );
    let root = Path::new(&local.descriptor.root);
    super::fence::local_path(root)?;
    let retained = {
        let _life = runtime.fleet_source_guard()?;
        let _gate = gate
            .lock()
            .map_err(|_| anyhow::anyhow!("directory gate poisoned"))?;
        runtime.policy.resolve(&local.descriptor.root)?;
        anchors(root)?
    };
    let actual = runtime.scan_fleet_manifest_with_rules(
        root,
        local.descriptor.limits.scan_limits(),
        &ScanRules::new(local.descriptor.exclusions.clone())?,
        cancel,
    )?;
    ensure!(
        same_manifest(actual.manifest(), &local.manifest),
        "directory plan stale at local approval"
    );
    let owner = ApprovedDirectory {
        runtime,
        gate,
        plan_id: plan.id().into(),
        role,
        anchors: Arc::new(retained),
        created_dirs: None,
        allow_replace: approval.allow_replace,
    };
    owner.check_root(cancel)?;
    Ok(owner)
}
impl ApprovedDirectory<'_> {
    fn check_root(&self, cancel: &CancelToken) -> Result<()> {
        let _life = self.runtime.fleet_source_guard()?;
        let _gate = self
            .gate
            .lock()
            .map_err(|_| anyhow::anyhow!("directory gate poisoned"))?;
        self.check_root_under_gate(cancel)
    }
    fn check_root_under_gate(&self, cancel: &CancelToken) -> Result<()> {
        ensure!(!cancel.is_cancelled(), "directory apply cancelled");
        for a in self.anchors.iter() {
            ensure!(
                object_id(&a.file, true)? == a.id
                    && object_id(&open_object(&a.path, true)?, true)? == a.id,
                "approved directory object changed"
            );
        }
        Ok(())
    }
    fn inspect(
        &self,
        review: &ReviewPlan,
        file: &super::sync_plan::PlannedFile,
        cancel: &CancelToken,
    ) -> Result<Option<ObservedFile>> {
        let _life = self.runtime.fleet_source_guard()?;
        let _gate = self
            .gate
            .lock()
            .map_err(|_| anyhow::anyhow!("directory gate poisoned"))?;
        self.inspect_under_gate(review, file, cancel)
    }
    fn inspect_under_gate(
        &self,
        review: &ReviewPlan,
        file: &super::sync_plan::PlannedFile,
        cancel: &CancelToken,
    ) -> Result<Option<ObservedFile>> {
        let local = expected(review, self.role);
        let root = Path::new(&local.descriptor.root);
        let path = root.join(&file.path);
        self.check_root_under_gate(cancel)?;
        self.runtime
            .policy
            .resolve(path.to_str().context("nonUTF8 planned path")?)?;
        // Keep every existing descendant directory while hashing the selected file.
        let mut parents = Vec::new();
        let mut parent = root.to_path_buf();
        let parts: Vec<_> = file.path.split('/').collect();
        for part in &parts[..parts.len() - 1] {
            parent.push(part);
            match open_object(&parent, true) {
                Ok(fd) => {
                    object_id(&fd, true)?;
                    if let Some(expected) = self.created_dirs.as_ref().and_then(|m| m.get(&parent))
                    {
                        let private = super::identity::open_private(&parent, true)?;
                        ensure!(
                            &super::fence::directory_id(&private)? == expected
                                && object_id(&fd, true)? == object_id(&private, true)?,
                            "prepared target directory object changed"
                        );
                    }
                    parents.push(fd);
                }
                Err(e) => {
                    return Err(e.context(
                        "planned parent missing; directory creation is not implied by review",
                    ));
                }
            }
        }
        let expected = local
            .manifest
            .entries()
            .find(|(p, _)| *p == file.path)
            .map(|(_, e)| e);
        let Some(EntryKind::File {
            size,
            sha256: Some(digest),
            ..
        }) = expected
        else {
            ensure!(
                self.role == Direction::TargetToSource && expected.is_none(),
                "planned entry is not a file"
            );
            match std::fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                _ => anyhow::bail!("planned absent target exists or cannot be observed"),
            }
        };
        let mut object = open_object(&path, false)?;
        let id = object_id(&object, false)?;
        ensure!(
            object.metadata()?.len() == *size,
            "planned file size changed"
        );
        let mut hash = Sha256::new();
        let mut total = 0u64;
        let mut buf = zeroize::Zeroizing::new([0u8; 65536]);
        loop {
            ensure!(!cancel.is_cancelled(), "directory file check cancelled");
            let n = object.read(&mut buf[..])?;
            if n == 0 {
                break;
            }
            total = total
                .checked_add(n as u64)
                .context("directory file overflow")?;
            ensure!(total <= *size, "planned file grew");
            hash.update(&buf[..n]);
        }
        ensure!(
            total == *size && <[u8; 32]>::from(hash.finalize()) == *digest,
            "planned file content changed"
        );
        ensure!(
            object_id(&object, false)? == id
                && object_id(&open_object(&path, false)?, false)? == id
                && object.metadata()?.len() == *size,
            "planned file object changed"
        );
        self.check_root_under_gate(cancel)?;
        Ok(Some(ObservedFile {
            _file: object,
            id,
            _parents: parents,
        }))
    }
}
struct ObservedFile {
    _file: File,
    id: String,
    _parents: Vec<File>,
}
/// One global ordered run, with <=8 files per call and the original4096/512GiB
/// plan limits. Histories/receipts never reset between batches. The transport
/// factory must obtain ordinary fresh grants/routes itself; this type cannot
/// retire/reopen relay, setup or MCP scopes. Capacity refusal blocks this run.
pub struct DirectoryRun<'a, 'r> {
    review: &'a ReviewPlan,
    source: ApprovedDirectory<'r>,
    target: ApprovedDirectory<'r>,
    plan: SyncPlan,
    ledger: RunLedger,
    batch_limit: usize,
    batches: usize,
}
impl<'a, 'r> DirectoryRun<'a, 'r> {
    pub fn new(
        review: &'a ReviewPlan,
        source: ApprovedDirectory<'r>,
        target: ApprovedDirectory<'r>,
        template: &SyncTemplate<'_>,
        batch_limit: usize,
    ) -> Result<Self> {
        eligible(review)?;
        ensure!((1..=8).contains(&batch_limit), "directory batch limit1..8");
        ensure!(
            source.role == Direction::SourceToTarget
                && target.role == Direction::TargetToSource
                && source.plan_id == review.id()
                && target.plan_id == review.id(),
            "directory local approvals differ from reviewed plan/roles"
        );
        ensure!(
            !template.fleet_id.is_nil()
                && !template.transfer_id.is_nil()
                && template.deadline_ms > 0,
            "invalid directory run identities/deadline"
        );
        ensure!(
            template.source_root == review.source.descriptor.root
                && template.target_root == review.target.descriptor.root
                && template.source_device
                    == super::protocol::device_digest(&review.source.descriptor.device_id)?
                && template.target_device
                    == super::protocol::device_digest(&review.target.descriptor.device_id)?,
            "directory job template differs from approved endpoints"
        );
        let diff = super::manifest::diff(
            &review.source.manifest,
            &review.target.manifest,
            super::manifest::Comparison::Checksum,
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
            plan.directories().is_empty(),
            "directory creation requires a separately approved parent scope"
        );
        ensure!(
            !plan.files().iter().any(|f| f.job().overwrite)
                || (source.allow_replace && target.allow_replace),
            "both local replacement approvals required"
        );
        let ledger = RunLedger::new(&plan);
        Ok(Self {
            review,
            source,
            target,
            plan,
            ledger,
            batch_limit,
            batches: 0,
        })
    }
    pub fn plan(&self) -> &SyncPlan {
        &self.plan
    }
    pub fn ledger(&self) -> &RunLedger {
        &self.ledger
    }
    pub fn batches_completed(&self) -> usize {
        self.batches
    }
    pub async fn run_next_batch<'h, F, Fut>(
        &mut self,
        cancel: &CancelToken,
        mut prepare: F,
    ) -> Result<RunStatus>
    where
        F: FnMut(usize, JobSpec) -> Fut,
        Fut: std::future::Future<Output = Result<PreparedFile<'h>>>,
    {
        self.ledger.validate_plan(&self.plan)?;
        for position in 0..self.batch_limit {
            let Some(index) = self.ledger.driver_next_index()? else {
                if position > 0 {
                    self.batches += 1;
                }
                return Ok(self.ledger.status());
            };
            if cancel.is_cancelled() {
                self.ledger.cancel("directory cancelled before file")?;
                return Ok(self.ledger.status());
            }
            self.ledger.start_next()?;
            let file = &self.plan.files()[index];
            let observations = (|| {
                let source = self
                    .source
                    .inspect(self.review, file, cancel)?
                    .context("source file missing")?;
                let target = self.target.inspect(self.review, file, cancel)?;
                Ok::<_, anyhow::Error>((source, target))
            })();
            let (source_guard, target_guard) = match observations {
                Ok(v) => v,
                Err(e) => {
                    self.ledger.fail_with(
                        RetryDisposition::FreshApproval,
                        &format!("directory preflight: {e:#}"),
                    )?;
                    return Ok(self.ledger.status());
                }
            };
            let future = Box::pin(prepare(index, file.job().clone()));
            let prepared = tokio::select! {biased;_=cancel.wait()=>{self.ledger.cancel("directory cancelled during preparation")?;return Ok(self.ledger.status());},result=future=>result};
            let prepared = match prepared {
                Ok(p) => p,
                Err(e) => {
                    self.ledger.fail_with(
                        RetryDisposition::ReconcileBeforeResend,
                        &format!("directory preparation: {e:#}"),
                    )?;
                    return Ok(self.ledger.status());
                }
            };
            let binding = (|| {
                self.source.check_root(cancel)?;
                self.target.check_root(cancel)?;
                ensure!(
                    prepared.window.directory_binding(
                        self.source.runtime,
                        file.job(),
                        &source_guard.id
                    ) && prepared
                        .receiver
                        .directory_binding(self.target.runtime, file.job()),
                    "prepared directory owner Runtime/job/object differs"
                );
                Ok::<_, anyhow::Error>(())
            })();
            if let Err(e) = binding {
                drop(prepared);
                self.ledger.fail_with(
                    RetryDisposition::ReconcileBeforeResend,
                    &format!("directory binding: {e:#}"),
                )?;
                return Ok(self.ledger.status());
            }
            // The ordinary publisher rehashes the approved target pre-image. Do not keep
            // a refuse-delete read HANDLE across its atomic replacement attempt.
            drop(target_guard);
            let outcome = Box::pin(execute_file_cancellable(
                prepared.window,
                prepared.source,
                prepared.receiver,
                prepared.target,
                cancel,
            ))
            .await;
            drop(source_guard);
            match outcome {
                Ok(ExecOutcome::Settled(receipt)) => {
                    if let Err(e) = self.ledger.settle(&receipt) {
                        self.ledger.fail_with(
                            RetryDisposition::ReconcileBeforeResend,
                            &format!("directory receipt: {e:#}"),
                        )?;
                        return Ok(self.ledger.status());
                    }
                }
                Ok(ExecOutcome::Cancelled) => {
                    self.ledger.cancel("directory cancelled during DATA")?;
                    return Ok(self.ledger.status());
                }
                Err(e) => {
                    self.ledger.fail_with(
                        RetryDisposition::ReconcileBeforeResend,
                        &format!("directory transfer: {e:#}"),
                    )?;
                    return Ok(self.ledger.status());
                }
            }
        }
        self.batches += 1;
        Ok(self.ledger.status())
    }
}
#[cfg(test)]
#[path = "directory_apply_tests.rs"]
pub(crate) mod tests;
