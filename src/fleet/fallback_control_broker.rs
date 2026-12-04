//! Bounded relay forwarding only. Peers, not the relay, authenticate signatures.
use super::{CandidateCompletion, Delivery, Peer, SetupBroker, Stage, Table};
use crate::fleet::retirement_vote::{
    RETIREMENT_BYTES,
    relay_decision::{ACCEPTANCE_BYTES, decision_digest},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::time::Instant;
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Progress {
    votes: [Option<[u8; RETIREMENT_BYTES]>; 2],
    retirement_written: u8,
    acceptance_queued: u8,
    acceptance_written: u8,
}

impl Stage {
    pub(super) fn is_fallback(self) -> bool {
        matches!(self, Self::Retirement | Self::Acceptance)
    }
}

impl Delivery {
    pub(crate) fn fallback_round(&self) -> Option<Uuid> {
        self.stage.is_fallback().then_some(self.id)
    }
}

fn role(entry: &CandidateCompletion, peer: &Peer) -> Result<usize> {
    entry
        .peers
        .iter()
        .position(|p| p == peer)
        .context("wrong fallback role/generation")
}

fn decode<const N: usize>(text: &str) -> Result<[u8; N]> {
    ensure!(
        text.len() == (N * 4).div_ceil(3),
        "invalid fallback control payload length"
    );
    let mut out = [0; N];
    let n = URL_SAFE_NO_PAD
        .decode_slice(text.as_bytes(), &mut out)
        .context("invalid fallback control encoding")?;
    ensure!(n == N, "invalid fallback control payload size");
    Ok(out)
}

pub(crate) struct FallbackFrame {
    pub(crate) id: Uuid,
    pub(crate) stage: Stage,
    pub(crate) payload: String,
}

impl SetupBroker {
    pub(crate) fn fallback_frame(
        &self,
        frame: FallbackFrame,
        sender: &Peer,
        approval: ([u8; 32], Instant),
        now: Instant,
    ) -> Result<Delivery> {
        let FallbackFrame { id, stage, payload } = frame;
        let (grant, until) = approval;
        ensure!(now < until, "fallback control approval expired");
        let mut table = self
            .table
            .lock()
            .map_err(|_| anyhow::anyhow!("setup registry poisoned"))?;
        table.expire(now);
        let entry = table
            .completed_candidates
            .get_mut(&id)
            .context("fallback candidate setup absent/incomplete/expired")?;
        let from_role = role(entry, sender)?;
        ensure!(entry.grant == grant, "fallback control grant mismatch");
        let result = enqueue(&mut entry.forwarding, id, grant, from_role, stage, &payload);
        if let Err(error) = result {
            table.completed_candidates.remove(&id);
            return Err(error);
        }
        Ok(Delivery {
            id,
            from: sender.clone(),
            to: entry.peers[1 - from_role].clone(),
            stage,
            payload,
        })
    }
}

impl SetupBroker {
    /// Keep the broker state fixed until the caller records the presentation.
    /// The relay already holds the connection registry for this sync operation.
    pub(crate) fn with_fallback_presentation<T>(
        &self,
        id: Uuid,
        actor: &Peer,
        grant: [u8; 32],
        decision: [u8; 32],
        now: Instant,
        present: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let mut table = self
            .table
            .lock()
            .map_err(|_| anyhow::anyhow!("setup registry poisoned"))?;
        table.expire(now);
        let entry = table
            .completed_candidates
            .get(&id)
            .context("fallback control round absent")?;
        let role = role(entry, actor)?;
        let p = &entry.forwarding;
        let [Some(source), Some(target)] = &p.votes else {
            anyhow::bail!("fallback retirement declarations incomplete");
        };
        ensure!(
            entry.grant == grant
                && p.acceptance_queued & (1 << role) != 0
                && p.acceptance_written & (1 << (1 - role)) != 0,
            "fallback acceptance forwarding incomplete"
        );
        ensure!(
            decision_digest(source, target) == decision,
            "fallback presentation decision differs from forwarded acceptance"
        );
        present()
    }
}

fn enqueue(
    p: &mut Progress,
    id: Uuid,
    grant: [u8; 32],
    role: usize,
    stage: Stage,
    payload: &str,
) -> Result<()> {
    let bit = 1 << role;
    match stage {
        Stage::Retirement => {
            ensure!(p.votes[role].is_none(), "duplicate retirement declaration");
            let wire = decode::<RETIREMENT_BYTES>(payload)?;
            ensure!(
                wire[..3] == [1, role as u8, role as u8 + 1]
                    && wire[3..19] == *id.as_bytes()
                    && wire[19..51] == grant
                    && wire[51..83] != [0; 32],
                "retirement declaration binding mismatch"
            );
            if let Some(peer) = &p.votes[1 - role] {
                ensure!(
                    wire[51..83] == peer[51..83],
                    "retirement transcript mismatch"
                );
            }
            p.votes[role] = Some(wire);
        }
        Stage::Acceptance => {
            ensure!(
                p.acceptance_queued & bit == 0,
                "duplicate acceptance declaration"
            );
            ensure!(
                p.retirement_written & (1 << (1 - role)) != 0,
                "acceptance precedes peer retirement write"
            );
            let [Some(source), Some(target)] = &p.votes else {
                anyhow::bail!("acceptance precedes both retirement declarations")
            };
            let wire = decode::<ACCEPTANCE_BYTES>(payload)?;
            ensure!(
                wire[..3] == [1, role as u8, 1] && wire[3..35] == decision_digest(source, target),
                "acceptance declaration decision mismatch"
            );
            p.acceptance_queued |= bit;
        }
        _ => anyhow::bail!("not a fallback phase"),
    }
    Ok(())
}

pub(super) fn delivery_allowed(table: &Table, d: &Delivery, now: Instant) -> Result<()> {
    let entry = table
        .completed_candidates
        .get(&d.id)
        .context("fallback control round absent")?;
    let role = role(entry, &d.from)?;
    let bit = 1 << role;
    ensure!(
        now < entry.until && d.to == entry.peers[1 - role],
        "fallback delivery stale"
    );
    let p = &entry.forwarding;
    let valid = match d.stage {
        Stage::Retirement => p.votes[role].is_some() && p.retirement_written & bit == 0,
        Stage::Acceptance => {
            p.acceptance_queued & bit != 0
                && p.acceptance_written & bit == 0
                && p.retirement_written & bit != 0
        }
        _ => false,
    };
    ensure!(valid, "fallback delivery phase mismatch");
    Ok(())
}

pub(super) fn sent(table: &mut Table, d: &Delivery) {
    if let Some(entry) = table.completed_candidates.get_mut(&d.id)
        && let Ok(role) = role(entry, &d.from)
    {
        let bit = 1 << role;
        match d.stage {
            Stage::Retirement => entry.forwarding.retirement_written |= bit,
            Stage::Acceptance => entry.forwarding.acceptance_written |= bit,
            _ => (),
        }
    }
}
