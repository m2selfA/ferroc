//! Signed local QUIC retirement observations. This isolated exchange never
//! yields a lease, a ticket, a DATA carrier, or proof of remote consumption.
use super::{
    candidate_exchange::CandidateExchange,
    protocol::Direction,
    quic_probe::{
        ProbeTrust,
        direct_owner::{Attempt, Retirement, probe_source_as, probe_target_as},
    },
    relay_io::FleetLink,
    route_strategy::{DirectAddresses, RoutePlan},
    setup_config::CarrierInitiator,
    setup_lease::SetupLease,
    stun::ObservedDirectSocket,
};
use anyhow::{Context, Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use tokio::time::Instant;
use uuid::Uuid;

#[path = "relay_decision.rs"]
pub mod relay_decision;

const DOMAIN: &[u8] = b"ferroc:fleet:direct-retirement:v1\0";
const BODY: usize = 83;
pub const RETIREMENT_BYTES: usize = BODY + 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    round: Uuid,
    grant: [u8; 32],
    transcript: [u8; 32],
}

#[derive(Clone, Copy)]
pub(super) struct Vote {
    binding: Binding,
    role: Direction,
}

impl Vote {
    fn body(&self) -> [u8; BODY] {
        let mut body = [0; BODY];
        body[0] = 1;
        body[1] = self.role as u8;
        body[2] = match self.role {
            Direction::SourceToTarget => 1,
            Direction::TargetToSource => 2,
        };
        body[3..19].copy_from_slice(self.binding.round.as_bytes());
        body[19..51].copy_from_slice(&self.binding.grant);
        body[51..].copy_from_slice(&self.binding.transcript);
        body
    }

    fn signed_bytes(&self) -> Vec<u8> {
        [DOMAIN, &self.body()].concat()
    }

    pub(super) fn signing<'a>(&'a self, identity: &'a [u8; 32]) -> SigningMessage<'a> {
        SigningMessage {
            vote: self,
            identity,
        }
    }

    pub(super) fn verify(&self, peer: &[u8; 32], signature: &[u8; 64]) -> Result<()> {
        UnparsedPublicKey::new(&ED25519, peer)
            .verify(&self.signed_bytes(), signature)
            .map_err(|_| anyhow::anyhow!("retirement vote signature invalid"))
    }
}

pub(super) struct SigningMessage<'a> {
    vote: &'a Vote,
    identity: &'a [u8; 32],
}

impl SigningMessage<'_> {
    pub(super) fn identity_and_bytes(&self) -> ([u8; 32], Vec<u8>) {
        (*self.identity, self.vote.signed_bytes())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedBilateralRetirement {
    binding: Binding,
}

enum Outbound {
    Pending([u8; RETIREMENT_BYTES]),
    Taken,
    Written,
}

pub struct RetirementExchange {
    lease: Box<SetupLease>,
    binding: Binding,
    until: Instant,
    window: (u64, u64),
    outbound: Outbound,
    local_signature: [u8; 64],
    inbound: Option<[u8; 64]>,
    fault: bool,
}

pub(crate) enum PreferredAttempt {
    Direct(Box<PreferredDirect>),
    Retired(Box<RetirementExchange>),
}

pub(crate) struct PreferredDirect {
    lease: Box<SetupLease>,
    link: FleetLink,
}
impl PreferredDirect {
    pub(crate) fn role(&self) -> Direction {
        self.lease.role()
    }

    pub(super) fn into_transfer(mut self) -> Result<(SetupLease, FleetLink)> {
        self.lease.admit_preferred_direct(&self.link)?;
        Ok((*self.lease, self.link))
    }
}

impl RetirementExchange {
    /// The completed exchange, original plan and observed socket are consumed.
    /// Only an actual qualifying local retirement can reach the signer.
    pub async fn probe(
        candidates: CandidateExchange,
        plan: RoutePlan,
        addresses: DirectAddresses,
        socket: ObservedDirectSocket,
        server_name: &str,
        trust: ProbeTrust,
    ) -> Result<Self> {
        match Self::probe_preferred(
            candidates,
            plan,
            addresses,
            socket,
            server_name,
            trust,
            CarrierInitiator::FileRole,
        )
        .await?
        {
            PreferredAttempt::Retired(retired) => Ok(*retired),
            PreferredAttempt::Direct(_) => anyhow::bail!("direct attempt did not retire"),
        }
    }

    pub(crate) async fn probe_preferred(
        candidates: CandidateExchange,
        plan: RoutePlan,
        addresses: DirectAddresses,
        socket: ObservedDirectSocket,
        server_name: &str,
        trust: ProbeTrust,
        carrier_initiator: CarrierInitiator,
    ) -> Result<PreferredAttempt> {
        let (lease, round, window) =
            candidates.finish_retirement_setup(&plan, addresses, &socket)?;
        let mut lease = Box::new(lease);
        let binding = Binding {
            round,
            grant: lease.grant().digest(),
            transcript: lease.retirement_transcript(),
        };
        let role = lease.role();
        let until = plan.deadline();
        let dialer = match (role, carrier_initiator) {
            (Direction::SourceToTarget, CarrierInitiator::FileRole)
            | (Direction::TargetToSource, CarrierInitiator::PeerRole) => true,
            (Direction::SourceToTarget, CarrierInitiator::PeerRole)
            | (Direction::TargetToSource, CarrierInitiator::FileRole) => false,
        };
        let attempt = if dialer {
            probe_source_as(
                plan,
                addresses,
                server_name,
                trust,
                lease.grant(),
                socket,
                role,
            )
            .await?
        } else {
            probe_target_as(plan, addresses, trust, lease.grant(), socket, role).await?
        };
        let record = match attempt {
            Attempt::Retired(record) => record,
            Attempt::Pending(connection) => {
                ensure!(
                    connection.role() == role
                        && connection.grant_digest() == binding.grant
                        && connection.deadline() == until
                        && Instant::now() < until,
                    "direct connection does not match this setup"
                );
                lease.check_retirement_live(window)?;
                return Ok(PreferredAttempt::Direct(Box::new(PreferredDirect {
                    lease,
                    link: connection.into_link(),
                })));
            }
        };
        ensure!(
            record.deadline() == until
                && record.grant_digest() == binding.grant
                && matches!(
                    (dialer, record.reason()),
                    (true, Retirement::SourceConnectivityFailure)
                        | (false, Retirement::TargetNoIncomingAtCutoff)
                ),
            "retirement record does not match this setup"
        );
        ensure!(
            Instant::now() < until,
            "retirement exchange deadline expired"
        );
        let vote = Vote { binding, role };
        let signature = lease.sign_retirement_vote(&vote, window)?;
        ensure!(
            Instant::now() < until,
            "retirement exchange deadline expired"
        );
        let mut wire = [0; RETIREMENT_BYTES];
        wire[..BODY].copy_from_slice(&vote.body());
        wire[BODY..].copy_from_slice(&signature);
        Ok(PreferredAttempt::Retired(Box::new(Self {
            lease,
            binding,
            until,
            window,
            outbound: Outbound::Pending(wire),
            local_signature: signature,
            inbound: None,
            fault: false,
        })))
    }

    pub fn deadline(&self) -> Instant {
        self.until
    }

    pub(crate) fn peer_verified(&self) -> bool {
        self.inbound.is_some()
    }

    pub fn take_outbound(&mut self) -> Result<[u8; RETIREMENT_BYTES]> {
        self.checked(|x| {
            let Outbound::Pending(wire) = x.outbound else {
                anyhow::bail!("retirement vote already taken")
            };
            x.outbound = Outbound::Taken;
            Ok(wire)
        })
    }

    pub fn report_written(&mut self) -> Result<()> {
        self.checked(|x| {
            ensure!(
                matches!(x.outbound, Outbound::Taken),
                "no pending retirement vote write"
            );
            x.outbound = Outbound::Written;
            Ok(())
        })
    }

    pub fn receive(&mut self, wire: &[u8]) -> Result<()> {
        self.checked(|x| {
            ensure!(x.inbound.is_none(), "duplicate retirement vote");
            ensure!(
                wire.len() == RETIREMENT_BYTES,
                "invalid retirement vote size"
            );
            let peer = x.peer_vote();
            ensure!(
                wire[..BODY] == peer.body(),
                "retirement vote binding, role, or reason mismatch"
            );
            let signature: [u8; 64] = wire[BODY..]
                .try_into()
                .expect("checked retirement vote size");
            x.lease
                .verify_retirement_vote(&peer, &signature, x.window)?;
            x.inbound = Some(signature);
            Ok(())
        })
    }

    pub fn finish(mut self) -> Result<ObservedBilateralRetirement> {
        self.checked(|x| {
            x.verify_retirement_pair()?;
            Ok(ObservedBilateralRetirement { binding: x.binding })
        })
    }

    fn verify_retirement_pair(&mut self) -> Result<[u8; 64]> {
        ensure!(
            matches!(self.outbound, Outbound::Written),
            "retirement vote write not reported"
        );
        let signature = self.inbound.context("peer retirement vote not verified")?;
        let peer = self.peer_vote();
        self.lease
            .verify_retirement_vote(&peer, &signature, self.window)?;
        Ok(signature)
    }

    fn peer_vote(&self) -> Vote {
        let role = match self.lease.role() {
            Direction::SourceToTarget => Direction::TargetToSource,
            Direction::TargetToSource => Direction::SourceToTarget,
        };
        Vote {
            binding: self.binding,
            role,
        }
    }

    fn checked<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let result = (|| {
            ensure!(!self.fault, "retirement exchange closed");
            ensure!(
                Instant::now() < self.until,
                "retirement exchange deadline expired"
            );
            self.lease.check_retirement_live(self.window)?;
            let value = f(self)?;
            ensure!(
                Instant::now() < self.until,
                "retirement exchange deadline expired"
            );
            Ok(value)
        })();
        if result.is_err() {
            self.fault = true;
            self.lease.close();
        }
        result
    }
}
