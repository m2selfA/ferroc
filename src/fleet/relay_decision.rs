//! Accept one relay-only decision after both authenticated retirement votes.
//! A local receipt proves neither a peer's receipt nor permission to start DATA.
use super::{Binding, Direction, RETIREMENT_BYTES, RetirementExchange, Vote};
use anyhow::{Context, Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::time::Instant;
use zeroize::Zeroizing;

const DECISION_DOMAIN: &[u8] = b"ferroc:fleet:retired-carrier-decision:v1\0";
const ACCEPT_DOMAIN: &[u8] = b"ferroc:fleet:retired-carrier-accept:v1\0";
const RELAY: u8 = 1;
const BODY: usize = 35;
pub const ACCEPTANCE_BYTES: usize = BODY + 64;

fn encode(vote: Vote, signature: &[u8; 64]) -> [u8; RETIREMENT_BYTES] {
    let body = vote.body();
    let mut wire = [0; RETIREMENT_BYTES];
    wire[..body.len()].copy_from_slice(&body);
    wire[body.len()..].copy_from_slice(signature);
    wire
}

pub(in crate::fleet) fn decision_digest(
    source: &[u8; RETIREMENT_BYTES],
    target: &[u8; RETIREMENT_BYTES],
) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(DECISION_DOMAIN);
    hash.update([RELAY]);
    hash.update(source);
    hash.update(target);
    hash.finalize().into()
}

#[derive(Clone, Copy)]
pub(in crate::fleet) struct Acceptance {
    role: Direction,
    decision: [u8; 32],
}

impl Acceptance {
    fn body(self) -> [u8; BODY] {
        let mut bytes = [0; BODY];
        bytes[..3].copy_from_slice(&[1, self.role as u8, RELAY]);
        bytes[3..].copy_from_slice(&self.decision);
        bytes
    }

    fn signed_bytes(self) -> Vec<u8> {
        [ACCEPT_DOMAIN, &self.body()].concat()
    }

    pub(in crate::fleet) fn signing<'a>(&'a self, expected: &'a [u8; 32]) -> SigningMessage<'a> {
        SigningMessage {
            acceptance: self,
            expected,
        }
    }

    pub(in crate::fleet) fn verify(self, peer: &[u8; 32], signature: &[u8; 64]) -> Result<()> {
        UnparsedPublicKey::new(&ED25519, peer)
            .verify(&self.signed_bytes(), signature)
            .map_err(|_| anyhow::anyhow!("relay decision acceptance signature invalid"))
    }
}

pub(in crate::fleet) struct SigningMessage<'a> {
    acceptance: &'a Acceptance,
    expected: &'a [u8; 32],
}

impl SigningMessage<'_> {
    pub(in crate::fleet) fn identity_and_bytes(&self) -> ([u8; 32], Vec<u8>) {
        (*self.expected, self.acceptance.signed_bytes())
    }
}

/// Descriptive receipt for this endpoint only; it exports no active owner.
#[derive(Debug, PartialEq, Eq)]
pub struct ObservedRelayDecision {
    binding: Binding,
    role: Direction,
    digest: [u8; 32],
}

impl ObservedRelayDecision {
    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }
    pub fn role(&self) -> Direction {
        self.role
    }
}

enum Write {
    Pending([u8; ACCEPTANCE_BYTES]),
    Taken,
    Written,
}

pub struct RelayDecisionExchange {
    retirement: RetirementExchange,
    local: Acceptance,
    outbound: Write,
    inbound: Option<[u8; 64]>,
}

impl RetirementExchange {
    /// Consume the one retirement exchange after valid signatures from both roles.
    /// No equivalent constructor exists from historical observations or digests.
    pub fn begin_relay_decision(mut self) -> Result<RelayDecisionExchange> {
        let (local, wire) = self.checked(|r| {
            let peer_signature = r.verify_retirement_pair()?;
            let role = r.lease.role();
            let own = encode(
                Vote {
                    binding: r.binding,
                    role,
                },
                &r.local_signature,
            );
            let peer = encode(r.peer_vote(), &peer_signature);
            let decision = match role {
                Direction::SourceToTarget => decision_digest(&own, &peer),
                Direction::TargetToSource => decision_digest(&peer, &own),
            };
            let local = Acceptance { role, decision };
            let sig = r.lease.sign_relay_decision(&local, r.window)?;
            let mut wire = [0; ACCEPTANCE_BYTES];
            wire[..BODY].copy_from_slice(&local.body());
            wire[BODY..].copy_from_slice(&sig);
            Ok((local, wire))
        })?;
        Ok(RelayDecisionExchange {
            retirement: self,
            local,
            outbound: Write::Pending(wire),
            inbound: None,
        })
    }
}

impl RelayDecisionExchange {
    pub fn deadline(&self) -> Instant {
        self.retirement.deadline()
    }

    pub fn take_outbound(&mut self) -> Result<[u8; ACCEPTANCE_BYTES]> {
        self.retirement.checked(|_| {
            let Write::Pending(wire) = self.outbound else {
                anyhow::bail!("decision acceptance already taken")
            };
            self.outbound = Write::Taken;
            Ok(wire)
        })
    }

    pub fn report_written(&mut self) -> Result<()> {
        self.retirement.checked(|_| {
            ensure!(
                matches!(self.outbound, Write::Taken),
                "no pending decision acceptance write"
            );
            self.outbound = Write::Written;
            Ok(())
        })
    }

    pub fn receive(&mut self, wire: &[u8]) -> Result<()> {
        let peer = self.peer_acceptance();
        self.retirement.checked(|r| {
            ensure!(self.inbound.is_none(), "duplicate decision acceptance");
            ensure!(
                wire.len() == ACCEPTANCE_BYTES,
                "invalid decision acceptance size"
            );
            ensure!(
                wire[..BODY] == peer.body(),
                "decision acceptance carrier, role, or digest mismatch"
            );
            let signature = wire[BODY..]
                .try_into()
                .expect("checked decision acceptance size");
            r.lease.verify_relay_decision(&peer, &signature, r.window)?;
            self.inbound = Some(signature);
            Ok(())
        })
    }

    pub fn finish(mut self) -> Result<ObservedRelayDecision> {
        self.verify_acceptance()?;
        Ok(ObservedRelayDecision {
            binding: self.retirement.binding,
            role: self.local.role,
            digest: self.local.decision,
        })
    }

    /// Hand the live owner into the fallback presentation, not back to the
    /// ordinary request path. A matching ticket is still needed before join.
    pub fn present_fallback(mut self) -> Result<(serde_json::Value, AwaitingFallbackTicket)> {
        self.verify_acceptance()?;
        let id = self.retirement.binding.round;
        let decision = self.local.decision;
        let until = self.retirement.until;
        let mut lease = self.retirement.lease;
        let mut frame = lease.request_data_route(id)?;
        ensure!(
            Instant::now() < until,
            "fallback presentation deadline expired"
        );
        frame["fallbackDecision"] = serde_json::json!(decision);
        Ok((
            frame,
            AwaitingFallbackTicket {
                lease,
                until,
                decision,
            },
        ))
    }

    fn verify_acceptance(&mut self) -> Result<()> {
        let peer = self.peer_acceptance();
        self.retirement.checked(|r| {
            ensure!(
                matches!(self.outbound, Write::Written),
                "decision acceptance write not reported"
            );
            let signature = self
                .inbound
                .context("peer decision acceptance not verified")?;
            r.lease.verify_relay_decision(&peer, &signature, r.window)
        })
    }

    fn peer_acceptance(&self) -> Acceptance {
        Acceptance {
            role: self.retirement.peer_vote().role,
            decision: self.local.decision,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FallbackTicket {
    #[serde(rename = "type")]
    kind: String,
    id: uuid::Uuid,
    grant_digest: [u8; 32],
    fallback_decision: [u8; 32],
    ticket: String,
}

pub struct AwaitingFallbackTicket {
    lease: Box<super::SetupLease>,
    until: Instant,
    decision: [u8; 32],
}
impl AwaitingFallbackTicket {
    /// Read only from the relay control connection for the current setup.
    /// Absent, malformed or foreign delivery consumes the one-shot owner.
    pub fn accept(mut self, raw: &[u8]) -> Result<ReadyFallback> {
        ensure!(
            Instant::now() < self.until,
            "fallback ticket deadline expired"
        );
        ensure!(raw.len() <= 1024, "fallback ticket frame too large");
        let ticket: FallbackTicket = serde_json::from_slice(raw)
            .map_err(|_| anyhow::anyhow!("invalid fallback ticket frame"))?;
        let secret = Zeroizing::new(ticket.ticket);
        ensure!(
            ticket.kind == "fleetRoute" && ticket.fallback_decision == self.decision,
            "fallback ticket decision mismatch"
        );
        self.lease
            .accept_data_route(ticket.id, ticket.grant_digest, secret)?;
        ensure!(
            Instant::now() < self.until,
            "fallback ticket deadline expired"
        );
        Ok(ReadyFallback {
            lease: self.lease,
            until: self.until,
        })
    }
}

pub struct ReadyFallback {
    lease: Box<super::SetupLease>,
    until: Instant,
}
impl ReadyFallback {
    pub(crate) fn role(&self) -> Direction {
        self.lease.role()
    }

    pub fn deadline(&self) -> Instant {
        self.until
    }

    /// Consume the ticket into the existing link before releasing any file IO
    /// owner. The link retains the original absolute cutoff.
    pub async fn connect(
        mut self,
        net: &crate::network::Network,
        token: &str,
    ) -> Result<(super::SetupLease, crate::fleet::relay_io::FleetLink)> {
        ensure!(
            Instant::now() < self.until,
            "fallback connect deadline expired"
        );
        let link = self
            .lease
            .connect_link_until(net, token, self.until)
            .await?;
        self.lease.check_active()?;
        ensure!(
            Instant::now() < self.until,
            "fallback connect deadline expired"
        );
        Ok((*self.lease, link))
    }
}
