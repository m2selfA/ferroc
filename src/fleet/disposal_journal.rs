//! Schema14 durable LOCAL disposal intent for unsealed named v4 receive rows.
//! Metadata does not grant file deletion or infer absence. No v3 conversion.
use super::*;
use sha2::Digest;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisposalIntent {
    version: u16,
    id: Uuid,
    approved_by: Uuid,
    previous_owner: Uuid,
    previous_revision: u64,
    job_digest: [u8; 32],
    origin: StageReference,
    original_received: u64,
    bytes: u64,
    sha256: [u8; 32],
    completed_revision: Option<u64>,
    completed_by: Option<Uuid>,
}
impl DisposalIntent {
    pub fn id(&self) -> Uuid {
        self.id
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }
    pub fn origin(&self) -> &StageReference {
        &self.origin
    }
    pub fn completed(&self) -> bool {
        self.completed_revision.is_some()
    }
}
impl Snapshot {
    pub(crate) fn is_received_disposal_candidate(&self) -> bool {
        self.version == 4
            && self.disposal.is_none()
            && matches!(
                self.phase,
                Phase::Transferring | Phase::Interrupted | Phase::CancelRequested
            )
            && !self.job.overwrite
            && !self.verified
            && self.data_seal.is_none()
            && self.intent.is_none()
            && self.receipt.is_none()
            && self.absence_release.is_none()
            && self
                .stage
                .as_ref()
                .and_then(|s| s.allocation())
                .is_some_and(|a| !a.is_anonymous() && a.file_id().is_some())
            && self
                .retained
                .as_ref()
                .is_none_or(|s| s.migration.is_none() && s.migration_history.is_empty())
    }
    pub(super) fn validate_disposal(&self) -> Result<()> {
        let d = self.disposal.as_ref().context("disposal missing")?;
        ensure!(
            self.version == 14
                && d.version == 1
                && !self.owner.is_nil()
                && self.revision <= i64::MAX as u64
                && !d.id.is_nil()
                && !d.approved_by.is_nil()
                && !d.previous_owner.is_nil()
                && d.approved_by != d.previous_owner
                && d.previous_revision < self.revision
                && d.job_digest == self.job.digest()?
                && d.original_received == self.received
                && d.bytes <= self.job.bytes_total
                && d.bytes <= 1u64 << 30
                && (d.bytes != 0 || d.sha256 == <[u8; 32]>::from(sha2::Sha256::digest([])))
                && d.origin.reserved_bytes() == self.job.bytes_total,
            "invalid disposal identity/content/history"
        );
        let a = d
            .origin
            .allocation()
            .context("disposal origin lacks allocation")?;
        ensure!(
            !a.is_anonymous()
                && a.file_id().is_some()
                && a.database_id().is_some()
                && a.database_parent_id().is_some()
                && d.approved_by != a.original_owner(),
            "invalid disposal original object domain"
        );
        match (d.completed_revision, d.completed_by) {
            (None, None) => ensure!(
                self.phase == Phase::CancelRequested && self.stage.as_ref() == Some(&d.origin),
                "pending disposal must retain full allocation"
            ),
            (Some(revision), Some(by)) => ensure!(
                self.phase == Phase::Cancelled
                    && self.stage.is_none()
                    && !by.is_nil()
                    && revision > d.previous_revision
                    && revision == self.revision,
                "completed disposal must have explicit final observation"
            ),
            _ => anyhow::bail!("partial disposal completion record"),
        }
        // Reconstruct ONLY for validation; never returns a live owner or writer.
        // Original receive count/checkpoint and every non-disposal field survive.
        let mut original = self.clone();
        original.disposal = None;
        original.version = 4;
        original.stage = Some(d.origin.clone());
        original.owner = d.previous_owner;
        original.revision = d.previous_revision;
        original.phase = Phase::Interrupted;
        ensure!(
            original.is_received_disposal_candidate(),
            "disposal origin not a supported v4 row"
        );
        original.validate()
    }
}
impl Journal<'_> {
    #[cfg(any(windows, test))]
    fn save_disposal(tx: &Connection, key: &JobKey, revision: u64, s: &Snapshot) -> Result<()> {
        Self::save(tx, key, revision, s)?;
        // A trigger can suppress or alter writes. Verify the actual row/schema
        // in the same transaction before permitting irreversible filesystem IO.
        let actual = Self::load(tx, key)?.context("disposal write missing")?;
        let versions: Vec<i64> = {
            let mut q = tx.prepare("SELECT version FROM ferroc_fleet_meta LIMIT 2")?;
            q.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        ensure!(
            versions == [14] && serde_json::to_vec(&actual)? == serde_json::to_vec(s)?,
            "disposal transaction did not preserve exact intended record"
        );
        Ok(())
    }
    /// Caller must hold a freshly content-verified original object before this
    /// transaction. COMMIT the intent before performing any native disposition.
    #[cfg(any(windows, test))]
    pub(in crate::fleet) fn begin_received_disposal(
        &mut self,
        key: &JobKey,
        stopped: Uuid,
        revision: u64,
        file_id: &str,
        bytes: u64,
        sha256: [u8; 32],
    ) -> Result<Snapshot> {
        self.check_owner()?;
        let fence = self.fence.context("disposal requires native fence")?;
        ensure!(
            !stopped.is_nil() && stopped != self.owner,
            "invalid disposal stopped owner"
        );
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut s = Self::load(&tx, key)?.context("disposal job missing")?;
        ensure!(
            s.owner == stopped && s.revision == revision && s.is_received_disposal_candidate(),
            "disposal selected row/state changed"
        );
        let origin = s.stage.clone().context("disposal stage missing")?;
        let a = origin.allocation().context("disposal object missing")?;
        ensure!(
            a.original_owner() != self.owner
                && a.file_id() == Some(file_id)
                && a.database_id() == Some(fence.database_id())
                && a.database_parent_id() == Some(fence.database_parent_id()?.as_str())
                && bytes <= origin.reserved_bytes()
                && bytes <= 1u64 << 30,
            "disposal object/domain/content bound invalid"
        );
        let intent = DisposalIntent {
            version: 1,
            id: Uuid::new_v4(),
            approved_by: self.owner,
            previous_owner: s.owner,
            previous_revision: s.revision,
            job_digest: s.job.digest()?,
            origin,
            original_received: s.received,
            bytes,
            sha256,
            completed_revision: None,
            completed_by: None,
        };
        s.version = 14;
        s.owner = self.owner;
        s.phase = Phase::CancelRequested;
        s.disposal = Some(Box::new(intent));
        s.revision = s
            .revision
            .checked_add(1)
            .context("disposal revision overflow")?;
        ensure!(tx.execute("UPDATE ferroc_fleet_meta SET version=14 WHERE version IN(1,2,3,4,5,6,7,8,9,10,11,12,13,14)",[])?==1,"ambiguous disposal schema");
        Self::save_disposal(&tx, key, revision, &s)?;
        fence.check_connection(&tx)?;
        tx.commit()?;
        Ok(s)
    }
    /// Explicitly select the same persisted intent after the former holder has
    /// stopped. No filesystem, implicit retry, data resumption or debt release.
    #[cfg(any(windows, test))]
    pub(in crate::fleet) fn adopt_received_disposal(
        &mut self,
        key: &JobKey,
        stopped: Uuid,
        revision: u64,
        intent: Uuid,
    ) -> Result<Snapshot> {
        self.check_owner()?;
        ensure!(
            !stopped.is_nil() && stopped != self.owner,
            "invalid disposal stopped owner"
        );
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut s = Self::load(&tx, key)?.context("disposal job missing")?;
        ensure!(
            s.owner == stopped
                && s.revision == revision
                && s.disposal
                    .as_ref()
                    .is_some_and(|d| d.id == intent && !d.completed()),
            "disposal resume selection changed"
        );
        let allocation = s
            .stage
            .as_ref()
            .and_then(|s| s.allocation())
            .context("disposal live allocation missing")?;
        let fence = self.fence.context("disposal adoption needs fence")?;
        ensure!(
            allocation.database_id() == Some(fence.database_id())
                && allocation.database_parent_id() == Some(fence.database_parent_id()?.as_str()),
            "disposal adoption domain mismatch"
        );
        s.owner = self.owner;
        s.revision = s
            .revision
            .checked_add(1)
            .context("disposal revision overflow")?;
        Self::save_disposal(&tx, key, revision, &s)?;
        fence.check_connection(&tx)?;
        tx.commit()?;
        Ok(s)
    }
    /// Filesystem absence is re-observed under the caller's real gate in this
    /// same transaction. This is not the pre-DATA AbsenceRelease contract.
    #[cfg(any(windows, test))]
    pub(in crate::fleet) fn finish_received_disposal(
        &mut self,
        key: &JobKey,
        revision: u64,
        intent: Uuid,
        policy: &crate::config::Policy,
    ) -> Result<Snapshot> {
        self.check_owner()?;
        let fence = self.fence.context("disposal finish requires fence")?;
        let mut parent = None;
        let result = (|| {
            let tx = self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut s = Self::load(&tx, key)?.context("disposal job missing")?;
            ensure!(
                s.owner == self.owner
                    && s.revision == revision
                    && s.disposal
                        .as_ref()
                        .is_some_and(|d| d.id == intent && !d.completed()),
                "disposal completion selection changed"
            );
            let (_, held, _) = super::super::allocation::observe_retained_parent(policy, &s)?;
            let (view, _stage_parent) = super::super::reconcile::observe(&s, fence, policy)?;
            ensure!(
                view.state() == super::super::reconcile::ObjectState::Absent
                    && view.database_matches()
                    && view.origin_stopped()
                    && view.owner_recovered(),
                "disposal finalization requires current same-domain absence"
            );
            parent = Some(held);
            let next = s
                .revision
                .checked_add(1)
                .context("disposal revision overflow")?;
            let d = s.disposal.as_mut().context("disposal missing")?;
            d.completed_revision = Some(next);
            d.completed_by = Some(self.owner);
            s.stage = None;
            s.phase = Phase::Cancelled;
            s.revision = next;
            Self::save_disposal(&tx, key, revision, &s)?;
            fence.check_connection(&tx)?;
            tx.commit()?;
            Ok(s)
        })();
        drop(parent);
        result
    }
}

#[cfg(test)]
#[path = "disposal_journal_tests.rs"]
mod tests;
