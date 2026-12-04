//! One local candidate exchange before route presentation. It owns the original
//! setup lease until both local write and authenticated reception are observed.
use super::{candidate::DirectClaim, route_strategy::RoutePlan, setup_lease::SetupLease};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::net::{Ipv4Addr, SocketAddr};
use tokio::time::Instant;
use uuid::Uuid;

const VERSION: u8 = 1;
const RAW_BYTES: usize = 109;
/// Exact length of the unpadded Base64URL payload (excludes any transport envelope).
pub const CANDIDATE_PAYLOAD_BYTES: usize = 146;

fn encode(
    round: Uuid,
    claim: DirectClaim,
    signature: [u8; 64],
) -> Result<[u8; CANDIDATE_PAYLOAD_BYTES]> {
    let mut raw = [0; RAW_BYTES];
    raw[0] = VERSION;
    raw[1..17].copy_from_slice(round.as_bytes());
    for (addr, at) in [(claim.server(), 17), (claim.observed(), 23)] {
        let SocketAddr::V4(addr) = addr else {
            anyhow::bail!("candidate payload requires IPv4")
        };
        raw[at..at + 4].copy_from_slice(&addr.ip().octets());
        raw[at + 4..at + 6].copy_from_slice(&addr.port().to_be_bytes());
    }
    let (issued, expires) = claim.live_window()?;
    raw[29..37].copy_from_slice(&issued.to_be_bytes());
    raw[37..45].copy_from_slice(&expires.to_be_bytes());
    raw[45..].copy_from_slice(&signature);
    let mut text = [0; CANDIDATE_PAYLOAD_BYTES];
    let len = URL_SAFE_NO_PAD.encode_slice(raw, &mut text)?;
    ensure!(
        len == text.len(),
        "invalid candidate payload encoding length"
    );
    Ok(text)
}

fn decode(text: &[u8], expected: Uuid) -> Result<(DirectClaim, [u8; 64])> {
    ensure!(
        text.len() == CANDIDATE_PAYLOAD_BYTES,
        "invalid candidate payload size"
    );
    let mut raw = [0; RAW_BYTES];
    let len = URL_SAFE_NO_PAD
        .decode_slice(text, &mut raw)
        .context("invalid candidate payload encoding")?;
    ensure!(
        len == raw.len() && raw[0] == VERSION,
        "invalid candidate payload version or size"
    );
    ensure!(
        &raw[1..17] == expected.as_bytes(),
        "unexpected candidate exchange round"
    );
    let addr = |at: usize| {
        let ip = Ipv4Addr::from(<[u8; 4]>::try_from(&raw[at..at + 4]).unwrap());
        let port = u16::from_be_bytes(raw[at + 4..at + 6].try_into().unwrap());
        SocketAddr::from((ip, port))
    };
    let time = |at: usize| u64::from_be_bytes(raw[at..at + 8].try_into().unwrap());
    Ok((
        DirectClaim::new(addr(17), addr(23), time(29), time(37))?,
        raw[45..].try_into().unwrap(),
    ))
}

/// Check relay payload shape without authenticating a peer or granting a route.
pub(crate) fn validate_payload(round: Uuid, text: &[u8]) -> Result<()> {
    let (claim, _) = decode(text, round)?;
    claim.live_window()?;
    Ok(())
}

enum Outbound {
    Pending([u8; CANDIDATE_PAYLOAD_BYTES]),
    Taken,
    Written,
}

/// One round on one live owner. The round ID is a demux label, not a signature
/// input or identity; the signature is checked against the owner's transcript.
/// A local write report is not proof of delivery or peer acceptance.
pub struct CandidateExchange {
    owner: Option<SetupLease>,
    round: Uuid,
    plan_id: Uuid,
    observed_socket: Option<Uuid>,
    until: Instant,
    local_claim: DirectClaim,
    local_observation: (SocketAddr, SocketAddr),
    outbound: Outbound,
    inbound: Option<(DirectClaim, [u8; 64])>,
}

impl CandidateExchange {
    /// Start only after local observations exist. Reuse the original probe
    /// cutoff; this operation does not open a socket or reserve a carrier.
    pub fn start(
        mut owner: SetupLease,
        plan: &RoutePlan,
        round: Uuid,
        local_claim: DirectClaim,
        local_observation: (SocketAddr, SocketAddr),
    ) -> Result<Self> {
        ensure!(!round.is_nil(), "invalid candidate exchange round");
        let until = plan
            .direct_until()
            .context("local plan does not permit candidate exchange")?;
        ensure!(
            Instant::now() < until,
            "candidate exchange deadline expired"
        );
        owner.begin_candidate_exchange()?;
        let signature = owner.sign_candidate_observation(&local_claim)?;
        let payload = encode(round, local_claim, signature)?;
        ensure!(
            Instant::now() < until,
            "candidate exchange deadline expired"
        );
        Ok(Self {
            owner: Some(owner),
            round,
            plan_id: plan.local_id(),
            observed_socket: None,
            until,
            local_claim,
            local_observation,
            outbound: Outbound::Pending(payload),
            inbound: None,
        })
    }

    /// Start the retirement-capable exchange on one observed socket identity.
    /// A descriptive tuple alone cannot later authorize a retirement probe.
    pub fn start_observed(
        owner: SetupLease,
        plan: &RoutePlan,
        round: Uuid,
        local_claim: DirectClaim,
        socket: &super::stun::ObservedDirectSocket,
    ) -> Result<Self> {
        let mut exchange = Self::start(owner, plan, round, local_claim, socket.observation())?;
        exchange.observed_socket = Some(socket.observation_id());
        Ok(exchange)
    }

    pub fn deadline(&self) -> Instant {
        self.until
    }

    /// The caller must enforce the same cutoff on transport waits. A failed
    /// write/disconnect drops this exchange; its lease never returns to a queue.
    pub fn take_outbound(&mut self) -> Result<[u8; CANDIDATE_PAYLOAD_BYTES]> {
        self.checked(|exchange| {
            let Outbound::Pending(payload) = exchange.outbound else {
                anyhow::bail!("candidate payload already taken")
            };
            exchange.outbound = Outbound::Taken;
            Ok(payload)
        })
    }

    pub fn report_written(&mut self) -> Result<()> {
        self.checked(|exchange| {
            ensure!(
                matches!(exchange.outbound, Outbound::Taken),
                "no pending candidate write"
            );
            exchange.outbound = Outbound::Written;
            Ok(())
        })
    }

    /// Accept one authenticated observation, whether or not our write finished.
    pub fn receive(&mut self, text: &[u8]) -> Result<()> {
        self.checked(|exchange| {
            ensure!(exchange.inbound.is_none(), "duplicate candidate payload");
            let (claim, signature) = decode(text, exchange.round)?;
            exchange
                .owner
                .as_mut()
                .context("candidate exchange closed")?
                .verify_candidate_observation(&claim, &signature, exchange.local_observation)?;
            exchange.inbound = Some((claim, signature));
            Ok(())
        })
    }

    /// Return the original lease, not a route permit. Both observations must
    /// still be valid after possible transport delay. No fallback is performed.
    pub fn finish(mut self) -> Result<SetupLease> {
        self.checked(|exchange| {
            ensure!(
                matches!(exchange.outbound, Outbound::Written),
                "candidate write not reported"
            );
            let (claim, signature) = exchange.inbound.context("peer candidate not verified")?;
            let owner = exchange
                .owner
                .as_mut()
                .context("candidate exchange closed")?;
            owner.verify_candidate_observation(&claim, &signature, exchange.local_observation)?;
            owner.check_candidate_observations(&exchange.local_claim, &claim)
        })?;
        self.owner.take().context("candidate exchange closed")
    }

    pub(super) fn finish_retirement_setup(
        self,
        plan: &RoutePlan,
        addresses: super::route_strategy::DirectAddresses,
        socket: &super::stun::ObservedDirectSocket,
    ) -> Result<(SetupLease, Uuid, (u64, u64))> {
        ensure!(
            self.plan_id == plan.local_id(),
            "retirement probe changed route plan"
        );
        plan.require_direct_addresses(addresses)?;
        ensure!(
            self.observed_socket == Some(socket.observation_id()),
            "retirement probe changed observed socket"
        );
        ensure!(
            socket.observation() == self.local_observation
                && addresses.local() == socket.local_addr()
                && addresses.peer() == self.local_claim.observed(),
            "retirement probe changed candidate endpoints"
        );
        let round = self.round;
        let (peer, _) = self.inbound.context("peer candidate not verified")?;
        let (issued, expires) = self.local_claim.live_window()?;
        let (peer_issued, peer_expires) = peer.live_window()?;
        Ok((
            self.finish()?,
            round,
            (issued.max(peer_issued), expires.min(peer_expires)),
        ))
    }

    fn checked<T>(&mut self, operation: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let result = (|| {
            ensure!(self.owner.is_some(), "candidate exchange closed");
            ensure!(
                Instant::now() < self.until,
                "candidate exchange deadline expired"
            );
            let value = operation(self)?;
            ensure!(
                Instant::now() < self.until,
                "candidate exchange deadline expired"
            );
            Ok(value)
        })();
        if result.is_err() {
            self.owner.take();
        }
        result
    }
}
