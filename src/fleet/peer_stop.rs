//! Current-session cooperative stop observation. Not deletion or a receipt.
use super::{
    auth::PeerRecord,
    control::{Cancel, CancelReason, Cleanup, ControlBody, Status},
    lease::LeasedRecords,
    protocol::{Binding, Kind},
    state::Phase,
};
use anyhow::{Result, ensure};

/// Authenticated peer STATEMENT after this source requested stop. It does not
/// attest remote private IO or prove cleanup, publication rollback or ACK delivery.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerStopObservation {
    job_digest: [u8; 32],
    binding: Binding,
    bytes_received: u64,
    cleanup: Cleanup,
}
impl PeerStopObservation {
    pub fn bytes_received(&self) -> u64 {
        self.bytes_received
    }
    pub fn cleanup(&self) -> Cleanup {
        self.cleanup
    }
    pub fn job_digest(&self) -> [u8; 32] {
        self.job_digest
    }
    pub fn binding(&self) -> &Binding {
        &self.binding
    }
}
/// Consumes the source File/window first. Contains only the current leased
/// crypto owner and one cached Cancel; no DATA/FINISH/renew/new-owner entry.
/// ```compile_fail
/// fn no_clone(s:ferroc::fleet::peer_stop::AwaitingStop){let _=s.clone();}
/// ```
/// ```compile_fail
/// fn no_restore(){let _:ferroc::fleet::peer_stop::PeerStopObservation=serde_json::from_str("{}").unwrap();}
/// ```
pub struct AwaitingStop {
    records: LeasedRecords,
    cancel: Vec<u8>,
    max_received: u64,
    min_received: u64,
    done: bool,
    faulted: bool,
}
impl AwaitingStop {
    pub(super) fn new(
        mut records: LeasedRecords,
        max_received: u64,
        reason: CancelReason,
    ) -> Result<Self> {
        records.check_commit_admission()?;
        let cancel = records.seal_control(ControlBody::Cancel(Cancel { reason }))?;
        Ok(Self {
            records,
            cancel,
            max_received,
            min_received: 0,
            done: false,
            faulted: false,
        })
    }
    pub(super) fn with_received_floor(mut self, min: u64) -> Result<Self> {
        ensure!(
            min <= self.max_received,
            "stop floor exceeds encoded prefix"
        );
        self.min_received = min;
        Ok(self)
    }
    pub fn cancel_record(&self) -> &[u8] {
        &self.cancel
    }
    pub fn observe(&mut self, frame: &[u8]) -> Result<Option<PeerStopObservation>> {
        ensure!(!self.done && !self.faulted, "stop observer already ended");
        let peer = match self.records.open_record(frame) {
            Ok(p) => p,
            Err(e) => {
                if self.records.source_record_faulted() {
                    self.faulted = true;
                }
                return Err(e);
            }
        };
        let result = (|| {
            match peer {
                PeerRecord::Control { message, .. } => match message.body {
                    ControlBody::Status(Status {
                        phase: Phase::CancelRequested,
                        bytes_received,
                        bytes_committed: 0,
                        cleanup: Cleanup::Retained,
                        receipt: None,
                        error: None,
                    }) => {
                        ensure!(
                            (self.min_received..=self.max_received).contains(&bytes_received),
                            "peer stop count outside authenticated ACK/encoded bounds"
                        );
                        self.done = true;
                        Ok(Some(PeerStopObservation {
                            job_digest: self.records.grant().grant().job_digest,
                            binding: self.records.grant().grant().binding.clone(),
                            bytes_received,
                            cleanup: Cleanup::Retained,
                        }))
                    }
                    // Already queued flow controls can precede stop on the current
                    // target stream. They never release DATA or count as stop proof.
                    ControlBody::Ready(_) | ControlBody::ResumeReady(_) => Ok(None),
                    ControlBody::Ack(a) => {
                        ensure!(
                            a.received <= self.max_received,
                            "late ACK exceeds encoded prefix"
                        );
                        self.min_received = self.min_received.max(a.received);
                        Ok(None)
                    }
                    _ => anyhow::bail!("stop observer requires retained CancelRequested STATUS"),
                },
                PeerRecord::Duplicate { header }
                    if matches!(header.kind, Kind::Ack | Kind::Ready | Kind::ResumeReady) =>
                {
                    Ok(None)
                }
                _ => anyhow::bail!("unexpected stop control record"),
            }
        })();
        if result.is_err() {
            self.faulted = true;
            self.records.revoke();
        }
        result
    }
}
