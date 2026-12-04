//! Plan-bound task history on one existing Runtime task table.
//! No grant minting, receipt injection, task forgetting or transport rotation.
use super::*;
use crate::fleet::sync_plan::{MAX_PLAN_BYTES, MAX_PLAN_FILES, SyncPlan};
use std::{collections::BTreeSet, sync::Weak};
const MAX_DIRECTORY_PARENTS: usize = 8;
/// Private capability; can only be created from an explicitly locally approved
/// directory endpoint. It neither authenticates a peer nor authorizes DATA IO.
#[derive(Clone)]
pub(crate) struct DirectoryTaskScope {
    pub(super) id: Uuid,
    owner: Weak<Inner>,
}
pub(super) struct DirectoryParent {
    plan_id: String,
    members: Vec<([u8; 32], u64)>,
    pub(super) tasks: Vec<Uuid>,
    halted: bool,
}
impl DirectoryTaskScope {
    pub(crate) fn stop(&self) {
        if let Some(owner) = self.owner.upgrade() {
            let mut state = owner
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(parent) = state.directories.get_mut(&self.id) {
                parent.halted = true;
            }
        }
    }
}
impl State {
    pub(super) fn directory_member(&self, digest: &[u8; 32]) -> bool {
        self.directories
            .values()
            .any(|p| p.members.iter().any(|(d, _)| d == digest))
    }
    pub(super) fn check_directory(&self, id: Uuid, grant: &ValidatedGrant) -> Result<()> {
        ensure!(!self.closed, "fleet tasks stopped");
        let parent = self
            .directories
            .get(&id)
            .context("directory task scope absent")?;
        ensure!(!parent.halted, "directory task scope stopped");
        let next = parent.tasks.len();
        let member = parent
            .members
            .get(next)
            .context("directory task scope exhausted")?;
        ensure!(
            member.0 == grant.job().digest()? && member.1 == grant.job().bytes_total,
            "job is not next approved directory member"
        );
        if let Some(previous) = parent.tasks.last() {
            let entry = self
                .entries
                .get(previous)
                .context("directory prior task history missing")?;
            ensure!(
                entry.done.load(Ordering::Acquire),
                "directory prior task not drained"
            );
            let s = entry
                .snapshot
                .lock()
                .map_err(|_| anyhow::anyhow!("directory prior snapshot poisoned"))?;
            ensure!(
                !entry.cancel.is_cancelled()
                    && s.phase == TaskPhase::PeerReportedCompleted
                    && s.failure.is_none()
                    && s.peer_observation.is_some(),
                "directory prior task did not complete successfully"
            );
        }
        // At most one in flight for this parent; all parents together <=8. Ordinary
        // tasks retain their independently approved capacity and lifetime slots.
        ensure!(
            self.entries
                .values()
                .filter(|e| e.directory.is_some() && !e.done.load(Ordering::Acquire))
                .count()
                < MAX_DIRECTORY_PARENTS,
            "directory active task capacity exhausted"
        );
        Ok(())
    }
}
impl TransferTasks {
    pub(crate) fn open_directory(
        &self,
        plan_id: &str,
        plan: &SyncPlan,
    ) -> Result<DirectoryTaskScope> {
        ensure!(
            plan_id.len() == 69
                && plan_id.starts_with("plan-")
                && plan_id[5..].bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid reviewed directory plan id"
        );
        ensure!(
            plan.files().len() <= MAX_PLAN_FILES && plan.planned_bytes() <= MAX_PLAN_BYTES,
            "directory parent hard limit"
        );
        let mut members = Vec::with_capacity(plan.files().len());
        let mut jobs = BTreeSet::new();
        let mut total = 0u64;
        for file in plan.files() {
            let digest = file.job_digest()?;
            ensure!(jobs.insert(digest), "duplicate directory job");
            total = total
                .checked_add(file.bytes)
                .context("directory byte overflow")?;
            members.push((digest, file.bytes));
        }
        ensure!(
            total == plan.planned_bytes(),
            "directory planned byte mismatch"
        );
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?;
        ensure!(!state.closed, "fleet tasks stopped");
        ensure!(
            state.directories.len() < MAX_DIRECTORY_PARENTS,
            "directory parent history full"
        );
        ensure!(
            !state.directories.values().any(|p| p.plan_id == plan_id),
            "directory reviewed plan already registered"
        );
        let used_files: usize = state.directories.values().map(|p| p.members.len()).sum();
        let used_bytes: u64 = state
            .directories
            .values()
            .flat_map(|p| p.members.iter())
            .map(|(_, s)| *s)
            .sum();
        ensure!(
            members.len() <= MAX_PLAN_FILES - used_files && total <= MAX_PLAN_BYTES - used_bytes,
            "directory parent cumulative budget exhausted"
        );
        for (digest, _) in &members {
            ensure!(
                !state.directory_member(digest)
                    && !state.entries.values().any(|e| e.job_digest == *digest),
                "directory job already reserved or registered"
            );
        }
        let id = Uuid::new_v4();
        state.directories.insert(
            id,
            DirectoryParent {
                plan_id: plan_id.into(),
                members,
                tasks: vec![],
                halted: false,
            },
        );
        Ok(DirectoryTaskScope {
            id,
            owner: Arc::downgrade(&self.inner),
        })
    }
    pub(super) fn directory_owner(&self, scope: &DirectoryTaskScope) -> Result<()> {
        ensure!(
            Weak::ptr_eq(&scope.owner, &Arc::downgrade(&self.inner)),
            "directory task scope belongs to another table"
        );
        Ok(())
    }
    pub(crate) fn check_directory_task(
        &self,
        scope: &DirectoryTaskScope,
        grant: &ValidatedGrant,
        budget: Duration,
    ) -> Result<()> {
        ensure!(
            !budget.is_zero() && budget <= Duration::from_secs(300),
            "invalid fleet task budget"
        );
        ensure!(
            grant.lease_profile() == LeaseProfile::SingleOwner,
            "directory task requires single-owner profile"
        );
        tokio::runtime::Handle::try_current()
            .context("fleet tasks need an active Tokio runtime")?;
        self.directory_owner(scope)?;
        let state = self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("fleet task table poisoned"))?;
        state.check_directory(scope.id, grant)
    }
}
