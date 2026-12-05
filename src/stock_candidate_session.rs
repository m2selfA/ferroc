//! Connection-local pre-ticket candidate exchange for an explicitly configured round.
use crate::{
    fleet::{
        candidate_exchange::{CANDIDATE_PAYLOAD_BYTES, CandidateExchange, validate_payload},
        protocol::Direction,
        quic_probe::{DirectListener, ProbeTrust},
        relay_io::FleetLink,
        retirement_vote::{PreferredAttempt, RetirementExchange},
        route_strategy::{DirectAddresses, RoutePlan, RoutePreference},
        setup_config::{CandidateExchangeConfig, CandidateLocalObservation, CarrierInitiator},
        setup_lease::SetupLease,
        stun::ObservedDirectSocket,
    },
    network::Network,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Duration, Instant};
use uuid::Uuid;

// The existing Auto policy gives this dedicated exchange up to five seconds.
const PLAN_BUDGET: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Inbound<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    id: Uuid,
    from_device: &'a str,
    stage: &'a str,
    payload: &'a str,
}

pub(super) struct StockCandidateSession<'a> {
    config: &'a CandidateExchangeConfig,
    plan: Option<RoutePlan>,
    pending: Option<[u8; CANDIDATE_PAYLOAD_BYTES]>,
    exchange: Option<Box<CandidateExchange>>,
    observed_socket: Option<ObservedDirectSocket>,
    verified: bool,
    written: bool,
    done: bool,
}
pub(super) enum CandidateReady {
    Relay(Box<SetupLease>),
    Direct(Box<DirectCandidate>),
    Preferred(Box<PreferredCandidate>),
}

pub(super) struct PreferredCandidate {
    exchange: Box<CandidateExchange>,
    socket: ObservedDirectSocket,
    plan: RoutePlan,
    addresses: DirectAddresses,
    server_name: String,
    trust: ProbeTrust,
    carrier_initiator: CarrierInitiator,
}

impl PreferredCandidate {
    pub(super) fn deadline(&self) -> Instant {
        self.plan.deadline()
    }

    pub(super) async fn probe(self) -> Result<PreferredAttempt> {
        RetirementExchange::probe_preferred(
            *self.exchange,
            self.plan,
            self.addresses,
            self.socket,
            &self.server_name,
            self.trust,
            self.carrier_initiator,
        )
        .await
    }
}

pub(super) struct DirectCandidate {
    owner: SetupLease,
    socket: ObservedDirectSocket,
    plan: RoutePlan,
    addresses: DirectAddresses,
    server_name: String,
    trust: ProbeTrust,
    carrier_initiator: CarrierInitiator,
}

impl DirectCandidate {
    pub(super) fn role(&self) -> Direction {
        self.owner.role()
    }

    pub(super) async fn connect(self) -> Result<(SetupLease, FleetLink)> {
        let Self {
            mut owner,
            socket,
            plan,
            addresses,
            server_name,
            trust,
            carrier_initiator,
        } = self;
        owner.check_active()?;
        let grant = owner.grant();
        let dialer = match (owner.role(), carrier_initiator) {
            (Direction::SourceToTarget, CarrierInitiator::FileRole)
            | (Direction::TargetToSource, CarrierInitiator::PeerRole) => true,
            (Direction::SourceToTarget, CarrierInitiator::PeerRole)
            | (Direction::TargetToSource, CarrierInitiator::FileRole) => false,
        };
        let link = if dialer {
            crate::fleet::quic_probe::dial_direct_observed_as(
                &plan,
                addresses,
                &server_name,
                trust,
                grant,
                socket,
                owner.role(),
            )
            .await?
        } else {
            DirectListener::bind_observed(&plan, addresses, trust, grant, socket)?
                .accept_as(owner.role())
                .await?
        };
        Ok((owner, link))
    }
}

impl<'a> StockCandidateSession<'a> {
    pub(super) fn new(config: &'a CandidateExchangeConfig, network: &Network) -> Result<Self> {
        ensure!(
            network.allows_direct_udp(),
            "candidate exchange unavailable under local proxy policy"
        );
        Ok(Self {
            config,
            plan: None,
            pending: None,
            exchange: None,
            observed_socket: None,
            verified: false,
            written: false,
            done: false,
        })
    }

    pub(super) fn arm(&mut self, network: &Network) -> Result<Instant> {
        ensure!(self.plan.is_none(), "candidate session already armed");
        let plan = RoutePlan::new(network, RoutePreference::Auto, PLAN_BUDGET)?;
        let deadline = plan
            .direct_until()
            .context("candidate exchange no longer permitted")?;
        self.plan = Some(plan);
        Ok(deadline)
    }

    pub(super) fn round(&self) -> Uuid {
        self.config.round
    }

    pub(super) async fn begin(&mut self, id: Uuid, mut owner: SetupLease) -> Result<Value> {
        ensure!(
            id == self.round() && !self.done && self.exchange.is_none(),
            "unexpected candidate setup owner"
        );
        let plan = self
            .plan
            .as_ref()
            .context("candidate session not negotiated")?;
        let server = self.config.claim.server();
        let observation = match self.config.local {
            CandidateLocalObservation::Configured(observed) => (server, observed),
            CandidateLocalObservation::Stun(bind) => {
                owner.check_active()?;
                let socket = ObservedDirectSocket::observe(plan, bind, server)
                    .await
                    .context("stock candidate STUN observation failed")?;
                let observation = socket.observation();
                self.observed_socket = Some(socket);
                observation
            }
        };
        let mut exchange = Box::new(if self.config.allow_relay_fallback {
            CandidateExchange::start_observed(
                owner,
                plan,
                id,
                self.config.claim,
                self.observed_socket
                    .as_ref()
                    .context("original STUN socket missing")?,
            )?
        } else {
            CandidateExchange::start(owner, plan, id, self.config.claim, observation)?
        });
        if let Some(payload) = self.pending.take() {
            exchange.receive(&payload)?;
            self.verified = true;
        }
        let payload = String::from_utf8(exchange.take_outbound()?.to_vec())?;
        self.exchange = Some(exchange);
        Ok(json!({"type":"fleetSetup","request":{"stage":"candidate","id":id,"payload":payload}}))
    }

    pub(super) fn report_written(&mut self) -> Result<()> {
        self.exchange
            .as_mut()
            .context("candidate exchange missing")?
            .report_written()?;
        self.written = true;
        Ok(())
    }

    pub(super) fn receive(&mut self, raw: &str) -> Result<()> {
        ensure!(raw.len() <= 512, "candidate envelope too large");
        let inbound: Inbound<'_> =
            serde_json::from_str(raw).map_err(|_| anyhow::anyhow!("invalid candidate envelope"))?;
        let deadline = self
            .plan
            .as_ref()
            .and_then(RoutePlan::direct_until)
            .context("candidate session not negotiated")?;
        ensure!(
            Instant::now() < deadline && !self.done && !self.verified && self.pending.is_none(),
            "unexpected or expired candidate message"
        );
        ensure!(
            inbound.kind == "fleetSetup"
                && inbound.stage == "candidate"
                && inbound.id == self.round()
                && inbound.from_device == self.config.peer,
            "candidate round or peer mismatch"
        );
        if let Some(exchange) = self.exchange.as_mut() {
            exchange.receive(inbound.payload.as_bytes())?;
            self.verified = true;
        } else {
            // The relay may deliver a peer candidate while our setup waiter is
            // still installing the original lease. Keep only one exact payload.
            let payload = inbound.payload.as_bytes();
            validate_payload(self.round(), payload)?;
            self.pending = Some(
                payload
                    .try_into()
                    .context("invalid candidate payload length")?,
            );
        }
        Ok(())
    }

    pub(super) fn finish_if_ready(&mut self) -> Result<Option<CandidateReady>> {
        if self.done || !self.written || !self.verified {
            return Ok(None);
        }
        let exchange = self.exchange.take().context("candidate exchange missing")?;
        self.done = true;
        let Some(config) = self.config.direct.as_ref() else {
            drop(self.observed_socket.take());
            return Ok(Some(CandidateReady::Relay(Box::new(exchange.finish()?))));
        };
        let socket = self
            .observed_socket
            .take()
            .context("direct candidate missing its observed socket")?;
        let plan = self
            .plan
            .take()
            .context("direct candidate missing the original plan")?;
        let addresses =
            plan.approve_direct_addresses(socket.local_addr(), self.config.claim.observed())?;
        if self.config.allow_relay_fallback {
            return Ok(Some(CandidateReady::Preferred(Box::new(
                PreferredCandidate {
                    exchange,
                    socket,
                    plan,
                    addresses,
                    server_name: config.server_name.clone(),
                    trust: config.trust(),
                    carrier_initiator: config.carrier_initiator,
                },
            ))));
        }
        Ok(Some(CandidateReady::Direct(Box::new(DirectCandidate {
            owner: exchange.finish()?,
            socket,
            plan,
            addresses,
            server_name: config.server_name.clone(),
            trust: config.trust(),
            carrier_initiator: config.carrier_initiator,
        }))))
    }
}
