//! Schema13 atomic metadata handoff. No File, receiver, coverage or IO permission.
//! Bounded migration history supports repeated explicit recovery generations.
//! Each live admission still consumes a freshly approved dual-signed session
//! and rechecks File/parent/prefix under the gate.
use super::*;
use crate::fleet::{
    job::{FileGrant, LeaseProfile, ValidatedGrant},
    resume_condition::ResumeProposal,
};
use sha2::{Digest, Sha256};

pub(super) const MAX_MIGRATION_HISTORY: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MigrationHistory {
    transaction: Uuid,
    old_key: JobKey,
    new_key: JobKey,
    link_digest: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MigrationLink {
    version: u16,
    transaction: Uuid,
    owner: Uuid,
    old_revision: u64,
    old_job: JobSpec,
    new_job: JobSpec,
    next: FileGrant,
    origin: StageReference,
    checkpoint: PrefixCheckpoint,
    condition_digest: [u8; 32],
}
impl MigrationHistory {
    fn from_link(link: &MigrationLink) -> Result<Self> {
        Ok(Self {
            transaction: link.transaction,
            old_key: JobKey::from_job(&link.old_job),
            new_key: JobKey::from_job(&link.new_job),
            link_digest: link.digest()?,
        })
    }
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            !self.transaction.is_nil()
                && self.old_key != self.new_key
                && self.link_digest != [0; 32],
            "invalid migration history pointer"
        );
        Ok(())
    }
    fn matches(&self, link: &MigrationLink) -> Result<bool> {
        Ok(self.transaction == link.transaction
            && self.old_key == JobKey::from_job(&link.old_job)
            && self.new_key == JobKey::from_job(&link.new_job)
            && self.link_digest == link.digest()?)
    }
    fn peer_key(&self, current: &JobKey) -> Result<JobKey> {
        ensure!(
            *current == self.old_key || *current == self.new_key,
            "migration history endpoint mismatch"
        );
        Ok(if *current == self.old_key {
            self.new_key.clone()
        } else {
            self.old_key.clone()
        })
    }
}
impl MigrationLink {
    pub(super) fn origin(&self) -> &StageReference {
        &self.origin
    }
    fn digest(&self) -> Result<[u8; 32]> {
        let bytes = serde_json::to_vec(self)?;
        Ok(<[u8; 32]>::from(Sha256::digest(bytes)))
    }
    pub(super) fn validate(&self, s: &Snapshot) -> Result<()> {
        self.origin.validate()?;
        let a = self
            .origin
            .allocation()
            .context("migration origin allocation missing")?;
        let next = self
            .next
            .clone()
            .validate_for_profile(self.new_job.clone(), LeaseProfile::SingleOwner)?;
        let condition = ResumeProposal::build(&self.old_job, &self.checkpoint, &next)?;
        ensure!(
            self.version == 1
                && !self.transaction.is_nil()
                && !self.owner.is_nil()
                && self.owner != a.original_owner()
                && !a.is_anonymous()
                && a.file_id().is_some()
                && a.database_id().is_some()
                && a.database_parent_id().is_some()
                && JobKey::from_job(&self.old_job) != JobKey::from_job(&self.new_job)
                && self.origin.reserved_bytes() == self.old_job.bytes_total
                && self.old_revision > self.checkpoint.revision()
                && self.old_revision < i64::MAX as u64
                && condition.digest() == self.condition_digest,
            "invalid migration origin/condition"
        );
        let state = s
            .retained_stage()
            .context("migration retained state missing")?;
        let current = JobKey::from_job(s.job());
        let old_key = JobKey::from_job(&self.old_job);
        let new_key = JobKey::from_job(&self.new_job);
        ensure!(
            current == old_key || current == new_key,
            "migration row is not an endpoint"
        );
        if current == old_key {
            ensure!(
                s.version == 10
                    && s.job().digest()? == self.old_job.digest()?
                    && s.owner() == self.owner
                    && s.revision() == self.old_revision + 1
                    && s.phase() == Phase::Interrupted
                    && s.stage().is_none()
                    && s.received() <= s.job().bytes_total
                    && !s.verified
                    && s.intent.is_none()
                    && s.receipt.is_none()
                    && s.absence_release.is_none()
                    && s.data_seal.is_none()
                    && s.intent_binding.is_none()
                    && s.target_observation.is_none()
                    && s.settlement_origin.is_none()
                    && s.settlement_binding.is_none()
                    && state.checkpoint() == Some(&self.checkpoint),
                "invalid migrated origin history"
            );
        } else {
            ensure!(
                matches!(s.version, 4..=9) && s.job().digest()? == self.new_job.digest()?,
                "invalid migration successor"
            );
            let live = s
                .provenance_stage()
                .context("migration successor obligation missing")?;
            let mut expected = self.origin.clone();
            expected
                .allocation
                .as_mut()
                .context("origin allocation missing")?
                .owner = self.owner;
            ensure!(
                *live == expected && state.original_owner() == self.owner,
                "migration successor differs from original allocation"
            );
        }
        Ok(())
    }
    fn peer_has_link(peer: &Snapshot, link: &MigrationLink) -> Result<bool> {
        let Some(state) = peer.retained_stage() else {
            return Ok(false);
        };
        if state.migration.as_deref() == Some(link) {
            return Ok(true);
        }
        for history in &state.migration_history {
            if history.matches(link)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Historical observation must validate the entire reachable migration
    /// component in the SAME read transaction, not only this row's neighbours.
    /// Reuse each edge's existing full JobSpec/digest and reciprocal checks.
    /// A bounded worklist avoids recursion, duplicated snapshots and cycles.
    pub(super) fn check_observed_chain(c: &Connection, first: &Snapshot) -> Result<()> {
        let mut pending = std::collections::VecDeque::new();
        let mut seen = std::collections::HashSet::new();
        let first_key = JobKey::from_job(first.job());
        seen.insert(first_key.id());
        pending.push_back(first_key);
        while let Some(key) = pending.pop_front() {
            let row = Journal::load_one(c, &key)?.context("observed migration row missing")?;
            Self::check_pair(c, &row)?;
            let Some(state) = row.retained_stage() else {
                continue;
            };
            let Some(link) = state.migration.as_deref() else {
                continue;
            };
            let current = JobKey::from_job(row.job());
            let old = JobKey::from_job(&link.old_job);
            let new = JobKey::from_job(&link.new_job);
            let mut neighbours = vec![if current == old { new } else { old }];
            for history in &state.migration_history {
                neighbours.push(history.peer_key(&current)?);
            }
            for peer in neighbours {
                if !seen.contains(&peer.id()) {
                    ensure!(
                        seen.len() < MAX_JOBS,
                        "observed migration component exceeds journal budget"
                    );
                    seen.insert(peer.id());
                    pending.push_back(peer);
                }
            }
        }
        Ok(())
    }
    pub(super) fn check_pair(c: &Connection, s: &Snapshot) -> Result<()> {
        let Some(state) = s.retained.as_ref() else {
            return Ok(());
        };
        let Some(link) = state.migration.as_deref() else {
            ensure!(
                state.migration_history.is_empty(),
                "migration history has no current link"
            );
            return Ok(());
        };
        let current = JobKey::from_job(s.job());
        let old_key = JobKey::from_job(&link.old_job);
        let new_key = JobKey::from_job(&link.new_job);
        ensure!(
            current == old_key || current == new_key,
            "migration row is not an endpoint"
        );
        let peer_key = if current == old_key { new_key } else { old_key };
        let peer = Journal::load_one(c, &peer_key)?.context("migration peer missing")?;
        ensure!(
            Self::peer_has_link(&peer, link)?,
            "migration reciprocal link mismatch"
        );
        for history in &state.migration_history {
            history.validate()?;
            let historical_peer_key = history.peer_key(&current)?;
            let historical_peer = Journal::load_one(c, &historical_peer_key)?
                .context("historical migration peer missing")?;
            let historical_link = historical_peer
                .retained_stage()
                .and_then(|r| r.migration.as_deref())
                .context("historical migration anchor missing")?;
            ensure!(
                history.matches(historical_link)?,
                "historical migration reciprocal link mismatch"
            );
        }
        Ok(())
    }
}
impl Snapshot {
    /// Historical metadata only; not a live stage location, cleanup or IO right.
    pub fn migration_origin(&self) -> Option<&StageReference> {
        self.retained
            .as_ref()?
            .migration
            .as_ref()
            .map(|m| m.origin())
    }
    pub fn is_migrated_origin(&self) -> bool {
        self.version == 10
    }
}
impl Journal<'_> {
    /// Private metadata transition AFTER actual dual-proof/lease/File admission.
    /// Not a standalone IO permission or reconstructible coverage token.
    pub(in crate::fleet) fn begin_migrated_receive(
        &mut self,
        key: &JobKey,
        revision: u64,
        next: &ValidatedGrant,
        proposal: &ResumeProposal,
    ) -> Result<Snapshot> {
        let owner = self.owner;
        self.change(key, revision, |s, _| {
            ensure!(
                s.version == 4
                    && s.phase == Phase::Interrupted
                    && s.received == 0
                    && s.owner == owner
                    && !s.verified
                    && s.intent.is_none()
                    && s.receipt.is_none()
                    && s.data_seal.is_none(),
                "not an untouched migrated successor"
            );
            let link = s
                .retained
                .as_ref()
                .and_then(|r| r.migration.as_ref())
                .context("migration lineage missing")?;
            ensure!(
                link.owner == owner
                    && s.job() == next.job()
                    && link.next == *next.grant()
                    && link.condition_digest == proposal.digest()
                    && ResumeProposal::build(&link.old_job, &link.checkpoint, next)?
                        .canonical_bytes()
                        == proposal.canonical_bytes(),
                "migration live condition mismatch"
            );
            s.received = proposal.prefix_bytes();
            s.phase = Phase::Transferring;
            Ok(())
        })
    }

    /// Crate-internal METADATA primitive. It deliberately does not authenticate a
    /// peer, read the File or return an IO owner. No public/Runtime/tool caller.
    /// Failure after COMMIT is not rollback or automatic retry permission.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in crate::fleet) fn migrate_retained_reference(
        &mut self,
        key: &JobKey,
        revision: u64,
        next: &ValidatedGrant,
        proposal: &ResumeProposal,
        now_ms: u64,
    ) -> Result<(Snapshot, Snapshot)> {
        self.check_owner()?;
        let fence = self.fence.context("migration requires native fence")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut old = Self::load(&tx, key)?.context("migration job missing")?;
        ensure!(
            old.version == 4
                && old.phase == Phase::Interrupted
                && old.owner == self.owner
                && old.revision == revision,
            "migration needs exact recovered precommit row"
        );
        let state = old.retained.as_ref().context("retained opt-in missing")?;
        let mut history = state.migration_history.clone();
        if let Some(previous) = state.migration.as_deref() {
            ensure!(
                JobKey::from_job(&previous.new_job) == *key,
                "migration successor key differs from selected row"
            );
            ensure!(
                history.len() < MAX_MIGRATION_HISTORY,
                "migration history exhausted"
            );
            history.push(MigrationHistory::from_link(previous)?);
        } else {
            ensure!(history.is_empty(), "migration history has no current link");
        }
        let cp = state
            .checkpoint()
            .context("durable checkpoint missing")?
            .clone();
        let actual = ResumeProposal::build(old.job(), &cp, next)?;
        ensure!(
            actual.canonical_bytes() == proposal.canonical_bytes()
                && actual.digest() == proposal.digest(),
            "migration condition differs from current checkpoint"
        );
        ensure!(
            next.grant().issued_at_ms <= now_ms
                && now_ms < next.grant().expires_at_ms
                && now_ms < next.job().deadline_ms,
            "migration new grant time invalid"
        );
        let origin = old.stage.clone().context("migration stage debt missing")?;
        let a = origin
            .allocation()
            .context("migration allocation missing")?;
        ensure!(
            !a.is_anonymous()
                && a.original_owner() != self.owner
                && a.database_id() == Some(fence.database_id())
                && a.database_parent_id() == Some(fence.database_parent_id()?.as_str()),
            "migration stopped-origin/domain mismatch"
        );
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM (SELECT 1 FROM ferroc_fleet_jobs_v1 LIMIT 129)",
            [],
            |r| r.get(0),
        )?;
        ensure!(count < MAX_JOBS as i64, "journal capacity exhausted");
        let link = MigrationLink {
            version: 1,
            transaction: Uuid::new_v4(),
            owner: self.owner,
            old_revision: revision,
            old_job: old.job.clone(),
            new_job: next.job().clone(),
            next: next.grant().clone(),
            origin: origin.clone(),
            checkpoint: cp,
            condition_digest: proposal.digest(),
        };
        let mut stage = origin;
        stage
            .allocation
            .as_mut()
            .context("allocation missing")?
            .owner = self.owner;
        let live = stage.allocation().context("allocation missing")?;
        let new = Snapshot {
            version: 4,
            job: next.job().clone(),
            owner: self.owner,
            revision: 1,
            phase: Phase::Interrupted,
            stage: Some(stage.clone()),
            received: 0,
            verified: false,
            intent: None,
            receipt: None,
            absence_release: None,
            disposal: None,
            data_seal: None,
            intent_binding: None,
            target_observation: None,
            settlement_origin: None,
            settlement_binding: None,
            retained: Some(Box::new(RetainedStageState {
                version: 1,
                owner: self.owner,
                allocation: live.id(),
                file_id: live.file_id().context("file id missing")?.into(),
                parent_id: live.parent_id().into(),
                binding: next.grant().binding.clone(),
                enabled_revision: 1,
                checkpoint: None,
                migration: Some(Box::new(link.clone())),
                migration_history: Vec::new(),
            })),
        };
        old.stage = None;
        old.version = 10;
        old.revision = revision
            .checked_add(1)
            .filter(|r| *r <= i64::MAX as u64)
            .context("migration revision exhausted")?;
        let old_retained = old.retained.as_mut().context("retained state missing")?;
        old_retained.migration_history = history;
        old_retained.migration = Some(Box::new(link));
        old.validate()?;
        new.validate()?;
        ensure!(
            tx.execute(
                "UPDATE ferroc_fleet_meta SET version=CASE WHEN version=14 THEN 14 ELSE 13 END WHERE version IN(12,13,14)",
                []
            )? == 1,
            "migration schema requires12/13"
        );
        Self::save(&tx, key, revision, &old)?;
        let body = serde_json::to_string(&new)?;
        ensure!(body.len() <= MAX_ROW, "migration row bound exceeded");
        tx.execute("INSERT INTO ferroc_fleet_jobs_v1(k,fleet,idem,parameters,digest,revision,body) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![JobKey::from_job(new.job()).id(),new.job.fleet_id.to_string(),new.job.idempotency_key,new.job.parameter_digest()?.as_slice(),new.job.digest()?.as_slice(),new.revision as i64,body])?;
        Self::load(&tx, key)?.context("old migration row missing")?;
        Self::load(&tx, &JobKey::from_job(new.job()))?.context("new migration row missing")?;
        fence.check_connection(&tx)?;
        tx.commit()?;
        self.check_owner()?;
        Ok((old, new))
    }
}
