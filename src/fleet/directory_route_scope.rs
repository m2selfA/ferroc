//! Explicit native route membership. Neither peer/file authority nor a wire API.
use super::*;
use crate::fleet::sync_plan::{MAX_PLAN_BYTES, MAX_PLAN_FILES, SyncPlan};
const MAX_PARENTS: usize = 8;
pub(super) struct DirectoryParent {
    membership: Arc<super::super::directory_history::Parent>,
    plan_id: String,
    devices: [String; 2],
    members: Vec<([u8; 32], u64)>,
    rounds: Vec<Uuid>,
    closed: bool,
}
/// Native local routing approval for an immutable ordered directory plan.
/// Keeps original per-file dual presentation, ticket and TTL checks. Old route
/// entries stay spent; advancing requires the previous pair owners released.
/// This does not prove source/target completion or let the relay authorize IO.
pub struct DirectoryRouteApprovals {
    owner: Weak<RouteControl>,
    id: Uuid,
}
impl RouteState {
    pub(super) fn directory_member(&self, digest: &[u8; 32]) -> bool {
        self.directories
            .values()
            .any(|p| p.members.iter().any(|(d, _)| d == digest))
    }
}
impl LocalRouteApprovals {
    pub fn approve_directory(
        &self,
        plan_id: &str,
        plan: &SyncPlan,
        source_device: &str,
        target_device: &str,
    ) -> Result<DirectoryRouteApprovals> {
        ensure!(
            plan_id.len() == 69
                && plan_id.starts_with("plan-")
                && plan_id[5..].bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid directory route plan id"
        );
        ensure!(
            source_device != target_device,
            "directory route devices must differ"
        );
        let source = device_digest(source_device)?;
        let target = device_digest(target_device)?;
        ensure!(
            plan.files().len() <= MAX_PLAN_FILES && plan.planned_bytes() <= MAX_PLAN_BYTES,
            "directory route hard limit"
        );
        let mut members = Vec::new();
        let mut seen = HashSet::new();
        let mut bytes = 0u64;
        for file in plan.files() {
            let job = file.job();
            let digest = job.digest()?;
            ensure!(
                job.route.relay_permitted()
                    && job.source_device == source
                    && job.target_device == target,
                "directory route endpoint mismatch"
            );
            ensure!(seen.insert(digest), "duplicate directory route job");
            bytes = bytes
                .checked_add(job.bytes_total)
                .context("directory route byte overflow")?;
            members.push((digest, job.bytes_total));
        }
        ensure!(
            bytes == plan.planned_bytes(),
            "directory route size mismatch"
        );
        let control = self
            .inner
            .upgrade()
            .context("local DATA approval scope gone")?;
        let mut state = control
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("DATA control poisoned"))?;
        ensure!(!state.closed, "DATA approval scope stopped");
        #[cfg(any(windows, target_os = "linux"))]
        ensure!(
            state.catalog.is_none(),
            "catalog mount does not accept native directory additions"
        );
        ensure!(
            state.directories.len() < MAX_PARENTS,
            "directory route parent history full"
        );
        ensure!(
            !state.directories.values().any(|p| p.plan_id == plan_id),
            "directory route plan already approved"
        );
        let used: usize = state.directories.values().map(|p| p.members.len()).sum();
        let used_bytes: u64 = state
            .directories
            .values()
            .flat_map(|p| p.members.iter())
            .map(|(_, s)| *s)
            .sum();
        ensure!(
            members.len() <= MAX_PLAN_FILES - used && bytes <= MAX_PLAN_BYTES - used_bytes,
            "directory route cumulative budget full"
        );
        for (digest, _) in &members {
            ensure!(
                !state.directory_member(digest)
                    && !state
                        .entries
                        .values()
                        .any(|e| e.approval.grant.grant().job_digest == *digest),
                "directory route job reserved or spent"
            );
        }
        let membership = super::super::directory_history::Parent::new(plan_id, plan)?;
        let id = Uuid::new_v4();
        state.directories.insert(
            id,
            DirectoryParent {
                membership,
                plan_id: plan_id.into(),
                devices: [source_device.into(), target_device.into()],
                members,
                rounds: vec![],
                closed: false,
            },
        );
        Ok(DirectoryRouteApprovals {
            owner: Arc::downgrade(&control),
            id,
        })
    }
}
impl DirectoryRouteApprovals {
    #[cfg(test)]
    pub(crate) fn previous_pair_drained(&self) -> Result<bool> {
        let control = self.owner.upgrade().context("directory route scope gone")?;
        let state = control
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("DATA control poisoned"))?;
        let parent = state
            .directories
            .get(&self.id)
            .context("directory route parent absent")?;
        let Some(previous) = parent.rounds.last() else {
            return Ok(true);
        };
        let entry = state
            .entries
            .get(previous)
            .context("directory route history missing")?;
        ensure!(
            entry.activated && !entry.failed && entry.delivered == [true, true],
            "prior directory route did not deliver both tickets"
        );
        Ok(entry.drain.as_ref().is_some_and(|d| d.drained()))
    }
    pub fn approve_next(&self, id: Uuid, grant: ValidatedGrant, ttl: Duration) -> Result<()> {
        let control = self.owner.upgrade().context("directory route scope gone")?;
        let mut state = control
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("DATA control poisoned"))?;
        ensure!(!state.closed, "DATA approval scope stopped");
        let parent = state
            .directories
            .get(&self.id)
            .context("directory route parent absent")?;
        ensure!(!parent.closed, "directory route parent stopped");
        let expected = parent
            .members
            .get(parent.rounds.len())
            .context("directory route plan exhausted")?;
        ensure!(
            expected.0 == grant.job().digest()? && expected.1 == grant.job().bytes_total,
            "route is not next directory member"
        );
        if let Some(previous) = parent.rounds.last() {
            let e = state
                .entries
                .get(previous)
                .context("directory route history missing")?;
            ensure!(
                e.activated && !e.failed && e.delivered == [true, true],
                "previous directory route not fully delivered or failed"
            );
            ensure!(
                e.drain.as_ref().is_some_and(|d| d.drained()),
                "previous directory DATA pair owners not drained"
            );
        }
        let member = parent.membership.select(parent.rounds.len(), id, &grant)?;
        let approval = Approval {
            id,
            devices: parent.devices.clone(),
            grant,
            ttl,
            resume_condition_digest: None,
        };
        approval.validate()?;
        ensure!(!state.entries.contains_key(&id), "DATA approval id spent");
        for e in state.entries.values() {
            ensure!(
                e.approval.grant.digest() != approval.grant.digest()
                    && e.approval.grant.grant().job_digest != approval.grant.grant().job_digest,
                "DATA approval grant/job spent"
            );
        }
        let mut entry = Entry::new(approval);
        entry.directory = Some(self.id);
        entry.member = Some(member);
        state.entries.insert(id, entry);
        state
            .directories
            .get_mut(&self.id)
            .expect("checked parent")
            .rounds
            .push(id);
        Ok(())
    }
    /// Stops this parent's future approvals and closes its admitted pairs. It does
    /// not wait for their socket owners, remove spent entries or attest cleanup.
    pub fn stop(&self) -> Result<()> {
        let control = self.owner.upgrade().context("directory route scope gone")?;
        let mut state = control
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("DATA control poisoned"))?;
        state
            .directories
            .get_mut(&self.id)
            .context("directory parent absent")?
            .closed = true;
        state
            .directories
            .get(&self.id)
            .expect("checked parent")
            .membership
            .stop();
        for e in state
            .entries
            .values_mut()
            .filter(|e| e.directory == Some(self.id))
        {
            e.failed = true;
            control.fleet.close_grant(&e.approval.grant);
        }
        Ok(())
    }
}
