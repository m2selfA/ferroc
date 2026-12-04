use crate::fleet::{
    directory_catalog::ConfirmedDirectoryTarget,
    setup_agent::{SetupBackend, directory_offer},
    setup_config::SetupProvision,
    transport_driver::TransferOutcome,
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use tokio::time::Instant;
use uuid::Uuid;

struct Offer {
    id: Uuid,
    raw: String,
    received: Instant,
}

enum Phase {
    Idle,
    Arming(Offer),
    InFlight { id: Uuid, next: Option<Offer> },
}

impl Phase {
    fn select(&mut self, offer: Offer) -> Result<Option<Offer>> {
        match self {
            Self::Idle => Ok(Some(offer)),
            Self::Arming(_) => anyhow::bail!("directory already activating a target"),
            Self::InFlight { next, .. } => {
                ensure!(next.is_none(), "directory deferred offer slot occupied");
                *next = Some(offer);
                Ok(None)
            }
        }
    }

    fn after_drain(
        &mut self,
        id: Uuid,
        outcome: &Result<TransferOutcome>,
    ) -> Result<Option<Offer>> {
        let Self::InFlight { id: active, next } = std::mem::replace(self, Self::Idle) else {
            anyhow::bail!("directory target has no active member");
        };
        ensure!(
            active == id && matches!(outcome, Ok(TransferOutcome::TargetSettled(_))),
            "directory target did not settle its active member"
        );
        Ok(next)
    }
}

/// Owned by just one session invocation. Keep at most one bounded offer while a
/// local activation or the original predecessor transfer is still outstanding.
pub(super) struct DirectoryTargetSession {
    target: ConfirmedDirectoryTarget,
    phase: Phase,
}

impl DirectoryTargetSession {
    pub(super) fn new(target: ConfirmedDirectoryTarget) -> Self {
        Self {
            target,
            phase: Phase::Idle,
        }
    }

    pub(super) fn stock_scope(
        &self,
    ) -> Option<std::sync::Arc<crate::fleet::directory_scope::DirectoryScopeFence>> {
        self.target.stock_scope()
    }

    pub(super) fn offer_if_present(
        &mut self,
        runtime: &Runtime,
        provision: &SetupProvision,
        raw: &str,
    ) -> Result<bool> {
        let Some((id, sender, parsed)) = directory_offer(raw)? else {
            return Ok(false);
        };
        let expected = self.target.select_offer(id, &sender)?;
        provision.precheck_directory_offer(runtime, &expected, &parsed)?;
        let offer = Offer {
            id,
            raw: raw.to_owned(),
            received: Instant::now(),
        };
        if let Some(offer) = self.phase.select(offer)? {
            self.arm(offer)?;
        }
        Ok(true)
    }

    fn arm(&mut self, offer: Offer) -> Result<()> {
        // The original source/broker deadlines still apply. Queueing an offer
        // must not grant it a new period of eligibility.
        ensure!(
            offer.received.elapsed() < crate::fleet::setup_agent::ROUND_BUDGET,
            "directory offer expired waiting for target drain"
        );
        let admission = self
            .target
            .arm_next()?
            .context("directory has no pending target")?;
        ensure!(
            admission.round_id() == offer.id,
            "directory activation selected another round"
        );
        self.phase = Phase::Arming(offer);
        Ok(())
    }

    pub(super) fn expect_activation(&self, id: Uuid) -> Result<()> {
        ensure!(
            matches!(&self.phase, Phase::Arming(offer) if offer.id == id),
            "activation is not owned by this directory target session"
        );
        Ok(())
    }

    pub(super) fn armed(&mut self, id: Uuid, backend: &SetupBackend) -> Result<()> {
        self.expect_activation(id)?;
        let Phase::Arming(offer) = std::mem::replace(&mut self.phase, Phase::Idle) else {
            unreachable!("checked arming phase");
        };
        ensure!(
            offer.received.elapsed() < crate::fleet::setup_agent::ROUND_BUDGET,
            "directory offer expired waiting for local activation"
        );
        backend.receive(&offer.raw)?;
        self.phase = Phase::InFlight { id, next: None };
        Ok(())
    }

    pub(super) fn finish_directory_mtime(
        &mut self,
        check_stop: impl FnMut() -> Result<()>,
    ) -> Result<Option<usize>> {
        ensure!(
            matches!(self.phase, Phase::Idle),
            "cannot finalize while a target worker is active"
        );
        self.target.finish_directory_mtime(check_stop)
    }

    /// Called only for the joined target worker, after it closes the host.
    pub(super) fn drained(&mut self, id: Uuid, outcome: &Result<TransferOutcome>) -> Result<bool> {
        if let Some(offer) = self.phase.after_drain(id, outcome)? {
            self.arm(offer)?;
            return Ok(false);
        }
        Ok(self.target.all_members_selected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::control::{ParentDurability, Receipt};

    fn offer() -> Offer {
        Offer {
            id: Uuid::new_v4(),
            raw: String::new(),
            received: Instant::now(),
        }
    }
    fn settled() -> Result<TransferOutcome> {
        Ok(TransferOutcome::TargetSettled(Receipt {
            receipt_id: Uuid::new_v4(),
            size: 0,
            sha256: [0; 32],
            parent_durability: ParentDurability::Unsupported,
        }))
    }

    #[test]
    fn deferred_offer_stays_in_one_slot_until_its_predecessor_settles() {
        let active = Uuid::new_v4();
        let mut phase = Phase::InFlight {
            id: active,
            next: None,
        };
        let deferred = offer();
        let expected = (deferred.id, deferred.received);
        assert!(phase.select(deferred).unwrap().is_none());
        assert!(phase.select(offer()).is_err());
        let selected = phase.after_drain(active, &settled()).unwrap().unwrap();
        assert_eq!((selected.id, selected.received), expected);
        assert!(matches!(phase, Phase::Idle));
    }

    #[test]
    fn deferred_offer_is_not_selected_after_failure_stop_or_wrong_join() {
        let active = Uuid::new_v4();
        for (id, outcome) in [
            (active, Err(anyhow::anyhow!("test transfer failed"))),
            (
                active,
                Ok(TransferOutcome::TargetStoppedRetained { bytes_received: 0 }),
            ),
            (Uuid::new_v4(), settled()),
        ] {
            let mut phase = Phase::InFlight {
                id: active,
                next: Some(offer()),
            };
            assert!(phase.after_drain(id, &outcome).is_err());
            assert!(matches!(phase, Phase::Idle));
        }
        assert!(
            Phase::Arming(offer())
                .after_drain(active, &settled())
                .is_err()
        );
    }
}
