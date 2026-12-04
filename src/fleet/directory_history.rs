//! Bounded, process-local directory replay accounting shared by existing domains.
//! Tokens originate only from explicit native local plan approval. Not serde/wire.
#[cfg(test)]
#[path = "directory_history_tests.rs"]
mod tests;
use super::{
    job::{LeaseProfile, ValidatedGrant},
    sync_plan::{MAX_PLAN_BYTES, MAX_PLAN_FILES, SyncPlan},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Domain {
    LocalRound,
    Backend,
    Broker,
    Data,
}
pub(crate) struct Parent {
    id: Uuid,
    plan_id: String,
    members: Vec<([u8; 32], u64)>,
    bindings: Mutex<BTreeMap<Domain, Uuid>>,
    closed: AtomicBool,
}
#[derive(Clone)]
pub(crate) struct Member {
    parent: Arc<Parent>,
    index: usize,
    round: Uuid,
    grant: [u8; 32],
}
impl Parent {
    pub(crate) fn new(plan_id: &str, plan: &SyncPlan) -> Result<Arc<Self>> {
        ensure!(
            plan_id.len() == 69
                && plan_id.starts_with("plan-")
                && plan_id[5..].bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid directory plan id"
        );
        ensure!(
            plan.files().len() <= MAX_PLAN_FILES && plan.planned_bytes() <= MAX_PLAN_BYTES,
            "directory parent limits"
        );
        let mut seen = BTreeSet::new();
        let mut total = 0u64;
        let mut members = vec![];
        for file in plan.files() {
            let digest = file.job_digest()?;
            ensure!(seen.insert(digest), "duplicate directory member");
            total = total
                .checked_add(file.bytes)
                .context("directory byte overflow")?;
            members.push((digest, file.bytes));
        }
        ensure!(total == plan.planned_bytes(), "directory byte mismatch");
        Ok(Arc::new(Self {
            id: Uuid::new_v4(),
            plan_id: plan_id.into(),
            members,
            bindings: Mutex::new(BTreeMap::new()),
            closed: AtomicBool::new(false),
        }))
    }
    pub(crate) fn select(
        self: &Arc<Self>,
        index: usize,
        round: Uuid,
        grant: &ValidatedGrant,
    ) -> Result<Member> {
        ensure!(
            !self.closed.load(Ordering::Acquire) && !round.is_nil(),
            "directory parent closed/nil round"
        );
        let expected = self
            .members
            .get(index)
            .context("directory member index outside plan")?;
        ensure!(
            *expected == (grant.job().digest()?, grant.job().bytes_total)
                && grant.lease_profile() == LeaseProfile::SingleOwner,
            "directory member job/profile differs"
        );
        Ok(Member {
            parent: self.clone(),
            index,
            round,
            grant: grant.digest(),
        })
    }
    pub(crate) fn stop(&self) {
        let _guard = self
            .bindings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.closed.store(true, Ordering::Release);
    }
}
impl Member {
    pub(crate) fn round(&self) -> Uuid {
        self.round
    }
    pub(crate) fn verify(&self, round: Uuid, grant: &ValidatedGrant) -> Result<()> {
        ensure!(
            !self.parent.closed.load(Ordering::Acquire)
                && self.round == round
                && self.grant == grant.digest()
                && self.parent.members[self.index]
                    == (grant.job().digest()?, grant.job().bytes_total)
                && grant.lease_profile() == LeaseProfile::SingleOwner,
            "directory member round/grant closed or changed"
        );
        Ok(())
    }
}
struct Record {
    parent: Arc<Parent>,
    used: Vec<(Uuid, [u8; 32])>,
}
/// Each original domain owns one table for its lifetime. All spent records stay.
pub(crate) struct History {
    id: Uuid,
    domain: Domain,
    records: BTreeMap<Uuid, Record>,
}
impl History {
    pub(crate) fn new(domain: Domain) -> Self {
        Self {
            id: Uuid::new_v4(),
            domain,
            records: BTreeMap::new(),
        }
    }
    pub(crate) fn previous(&self, member: &Member) -> Option<Uuid> {
        self.records
            .get(&member.parent.id)
            .and_then(|r| r.used.last().map(|(id, _)| *id))
    }
    pub(crate) fn used(&self) -> usize {
        self.records.values().map(|r| r.used.len()).sum()
    }
    pub(crate) fn reserves(&self, job: &[u8; 32]) -> bool {
        self.records
            .values()
            .any(|r| r.parent.members.iter().any(|(d, _)| d == job))
    }
    /// Caller holds its existing domain mutex and has checked global replay and
    /// active limits. This final admission consumes the member before owner launch.
    pub(crate) fn admit(
        &mut self,
        member: &Member,
        round: Uuid,
        grant: &ValidatedGrant,
    ) -> Result<()> {
        member.verify(round, grant)?;
        let parent = &member.parent;
        let prior = self.records.get(&parent.id);
        ensure!(
            prior.map_or(0, |r| r.used.len()) == member.index,
            "directory member reordered or spent"
        );
        if let Some(record) = prior {
            ensure!(
                Arc::ptr_eq(&record.parent, parent),
                "directory parent identity changed"
            );
        } else {
            ensure!(self.records.len() < 8, "directory parent history full");
            let files: usize = self.records.values().map(|r| r.parent.members.len()).sum();
            let bytes: u64 = self
                .records
                .values()
                .flat_map(|r| r.parent.members.iter())
                .map(|(_, n)| *n)
                .sum();
            let requested: u64 = parent.members.iter().map(|(_, n)| *n).sum();
            ensure!(
                parent.members.len() <= MAX_PLAN_FILES - files
                    && requested <= MAX_PLAN_BYTES - bytes,
                "directory cumulative history limit"
            );
            ensure!(
                !self
                    .records
                    .values()
                    .any(|r| r.parent.plan_id == parent.plan_id),
                "directory plan id already spent"
            );
            for (d, _) in &parent.members {
                ensure!(
                    !self.reserves(d),
                    "directory member reserved by another parent"
                );
            }
        }
        let mut bindings = parent
            .bindings
            .lock()
            .map_err(|_| anyhow::anyhow!("directory parent binding poisoned"))?;
        ensure!(
            bindings.get(&self.domain).is_none_or(|id| *id == self.id),
            "directory parent cannot move to another domain instance"
        );
        ensure!(
            !parent.closed.load(Ordering::Acquire),
            "directory parent stopped before history commit"
        );
        bindings.insert(self.domain, self.id);
        self.records
            .entry(parent.id)
            .or_insert_with(|| Record {
                parent: parent.clone(),
                used: vec![],
            })
            .used
            .push((round, grant.digest()));
        Ok(())
    }
}
