//! Authenticated Cancel consumes a live unsealed receiver. Stage/debt retained.
use super::*;
use crate::fleet::{
    control::{Cleanup, ControlBody, Status},
    journal::Journal,
};

/// Cached authenticated status, available only after File and Operation drop.
/// Target transport write success is NOT proof the source accepted this status.
pub struct StoppedTarget {
    frame: Vec<u8>,
    bytes_received: u64,
}
impl StoppedTarget {
    pub fn status_record(&self) -> &[u8] {
        &self.frame
    }
    pub fn bytes_received(&self) -> u64 {
        self.bytes_received
    }
}
impl HostReceiver<'_, '_> {
    pub fn stop_on_cancel(mut self, encrypted: &[u8]) -> Result<StoppedTarget> {
        ensure!(
            !self.faulted
                && !self.published
                && self.snapshot.data_seal().is_none()
                && self.renewal.is_none(),
            "stop requires healthy unsealed receiver with no renewal in progress"
        );
        let host = self.operation.host;
        let (frame, bytes_received) = {
            let _gate = host
                .gate
                .lock()
                .map_err(|_| anyhow::anyhow!("filesystem gate poisoned"))?;
            commit_admission::no_wait(host, |db| {
                let before = Journal::existing_fenced(&mut db.connection, &db.fence)?
                    .get(&JobKey::from_job(self.snapshot.job()))?
                    .context("stop row missing")?;
                let _parent = self.current_snapshot(db, &before)?;
                match self.records.open_record(encrypted)? {
                    PeerRecord::Control { message, .. }
                        if matches!(message.body, ControlBody::Cancel(_)) => {}
                    _ => anyhow::bail!("receiver stop requires fresh authenticated Cancel"),
                }
                // No data sync or coverage/durability claim. Persist current
                // received count with cancellation in one same-row transaction.
                let bytes = self.ranges.received();
                let key = JobKey::from_job(self.snapshot.job());
                let stopped = Journal::existing_fenced(&mut db.connection, &db.fence)?
                    .request_receiver_stop(&key, self.snapshot.revision(), bytes)?;
                let _parent = check_stage(db, &stopped, &self.file, host, false)?;
                let actual = Journal::existing_fenced(&mut db.connection, &db.fence)?
                    .get(&key)?
                    .context("stop row missing after commit")?;
                ensure!(
                    serde_json::to_vec(&actual)? == serde_json::to_vec(&stopped)?,
                    "stop row changed after commit"
                );
                let status = Status {
                    phase: Phase::CancelRequested,
                    bytes_received: bytes,
                    bytes_committed: 0,
                    cleanup: Cleanup::Retained,
                    receipt: None,
                    error: None,
                };
                let frame = self.records.seal_control(ControlBody::Status(status))?;
                Ok((frame, bytes))
            })?
        };
        // Declaration order already closes File before the host Operation;
        // explicitly drop the entire owner before returning any status bytes.
        drop(self);
        Ok(StoppedTarget {
            frame,
            bytes_received,
        })
    }
}
