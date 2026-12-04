//! Explicit Windows v4 disposal: persist intent, dispose original object, then
//! separately prove absence. Pending intent keeps all debt and blocks DATA.
use super::{
    allocation, discard_empty,
    fence::{FencedConnection, file_id},
    identity::open_stage,
    journal::{JobKey, Journal, Snapshot},
};
use crate::config::Policy;
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    sync::{Arc, Mutex},
    time::Duration,
};
use uuid::Uuid;

pub(crate) struct ReceivedDisposalApproval {
    pub stopped_owner: Uuid,
    pub expected_revision: u64,
    pub file_id: String,
    pub bytes: u64,
    pub sha256: [u8; 32],
    pub intent: Option<Uuid>,
    pub confirm_absent: bool,
}
impl ReceivedDisposalApproval {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            !self.stopped_owner.is_nil()
                && self.expected_revision > 0
                && !self.file_id.is_empty()
                && self.file_id.len() <= 64
                && self.bytes <= 1u64 << 30
                && self.intent.is_none_or(|id| !id.is_nil())
                && (!self.confirm_absent || self.intent.is_some()),
            "invalid received disposal selection"
        );
        Ok(())
    }
}
struct HeldStage {
    file: File,
    _parent: File,
    path: std::path::PathBuf,
}
fn selected(row: &Snapshot, a: &ReceivedDisposalApproval) -> Result<()> {
    ensure!(
        row.owner() == a.stopped_owner && row.revision() == a.expected_revision,
        "received disposal owner/revision drift"
    );
    let origin = row
        .stage()
        .context("received disposal live allocation missing")?;
    let allocation = origin
        .allocation()
        .context("received disposal allocation missing")?;
    ensure!(
        !allocation.is_anonymous()
            && allocation.file_id() == Some(a.file_id.as_str())
            && a.bytes <= origin.reserved_bytes(),
        "received disposal original file/length drift"
    );
    match (row.disposal(), a.intent) {
        (None, None) => ensure!(
            row.is_received_disposal_candidate() && !a.confirm_absent,
            "not an unsealed v4 disposal candidate"
        ),
        (Some(d), Some(id)) => ensure!(
            d.id() == id && !d.completed() && d.bytes() == a.bytes && d.sha256() == a.sha256,
            "received disposal persisted content/intent changed"
        ),
        _ => anyhow::bail!("new and pending disposal selections cannot substitute"),
    }
    Ok(())
}
fn prepare(row: &Snapshot, policy: &Policy, a: &ReceivedDisposalApproval) -> Result<HeldStage> {
    let stage = row.stage().context("stage missing")?;
    let (_, parent, parent_id) = allocation::observe_retained_parent(policy, row)?;
    let allocation = stage.allocation().context("allocation missing")?;
    ensure!(
        parent_id == allocation.parent_id(),
        "received disposal parent changed"
    );
    let original = open_stage(stage.path())?;
    ensure!(
        file_id(&original)? == a.file_id,
        "received disposal object substituted"
    );
    let mut file = discard_empty::reopen_discard(&original)?;
    drop(original);
    discard_empty::verify_content(&mut file, stage.path(), &a.file_id, a.bytes, a.sha256)?;
    Ok(HeldStage {
        file,
        _parent: parent,
        path: stage.path().to_owned(),
    })
}
impl FencedConnection {
    pub(crate) fn dispose_received_stage(
        &mut self,
        key: &JobKey,
        policy: &Policy,
        gate: Arc<Mutex<()>>,
        a: ReceivedDisposalApproval,
    ) -> Result<Snapshot> {
        self.dispose_received_between(key, policy, gate, a, || Ok(()), || Ok(()))
    }
    fn dispose_received_between(
        &mut self,
        key: &JobKey,
        policy: &Policy,
        gate: Arc<Mutex<()>>,
        a: ReceivedDisposalApproval,
        after_intent: impl FnOnce() -> Result<()>,
        after_delete: impl FnOnce() -> Result<()>,
    ) -> Result<Snapshot> {
        a.validate()?;
        let prior: i64 = self
            .connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))?;
        let restore =
            Duration::from_millis(u64::try_from(prior).context("invalid SQLite timeout")?);
        self.connection.busy_timeout(Duration::ZERO)?;
        let outcome =
            (|| {
                let _gate = gate
                    .lock()
                    .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
                let row = Journal::existing_fenced(&mut self.connection, &self.fence)?
                    .get(key)?
                    .context("received disposal job missing")?;
                selected(&row, &a)?;
                ensure!(
                    a.stopped_owner != self.fence.owner,
                    "disposal requires stopped former owner"
                );
                // The existing object is fully verified BEFORE persistent intent.
                // For absent finalization require absence before ownership changes too.
                let mut held = if a.confirm_absent {
                    let (_, parent, _) = allocation::observe_retained_parent(policy, &row)?;
                    let (v, _) = super::reconcile::observe(&row, &self.fence, policy)?;
                    ensure!(
                        v.state() == super::reconcile::ObjectState::Absent
                            && v.database_matches()
                            && v.origin_stopped(),
                        "missing-object finalization not currently safe"
                    );
                    drop(parent);
                    None
                } else {
                    Some(prepare(&row, policy, &a)?)
                };
                let pending = if let Some(id) = a.intent {
                    Journal::existing_fenced(&mut self.connection, &self.fence)?
                        .adopt_received_disposal(key, a.stopped_owner, a.expected_revision, id)?
                } else {
                    Journal::existing_fenced(&mut self.connection, &self.fence)?
                        .begin_received_disposal(
                            key,
                            a.stopped_owner,
                            a.expected_revision,
                            &a.file_id,
                            a.bytes,
                            a.sha256,
                        )?
                };
                let id = pending.disposal().context("persisted intent missing")?.id();
                after_intent()?;
                if let Some(mut stage) = held.take() {
                    // SQL fsync can be slow. Recheck exact held bytes/namespace after
                    // intent COMMIT; never use a stale precommit hash as deletion right.
                    let (_, _parent, parent_id) =
                        allocation::observe_retained_parent(policy, &pending)?;
                    ensure!(
                        parent_id
                            == pending
                                .stage()
                                .context("lost stage")?
                                .allocation()
                                .context("lost allocation")?
                                .parent_id(),
                        "parent changed after intent"
                    );
                    self.fence.check_connection(&self.connection)?;
                    discard_empty::verify_content(
                        &mut stage.file,
                        &stage.path,
                        &a.file_id,
                        a.bytes,
                        a.sha256,
                    )?;
                    discard_empty::mark_delete(&stage.file)?;
                    drop(stage);
                    after_delete()?;
                }
                Journal::existing_fenced(&mut self.connection, &self.fence)?
                    .finish_received_disposal(key, pending.revision(), id, policy)
            })();
        self.connection.busy_timeout(restore)?;
        outcome.context("received disposal may have committed intent or removed stage; inspect current intent/debt before an explicit continuation")
    }
}
#[cfg(test)]
#[path = "discard_received_tests.rs"]
mod tests;
