//! Isolated single-attempt QUIC owners for future bilateral route choice.
//! Neither return value is a wire vote, a lease, or a DATA/relay permit.
use super::{
    AuthenticatedDirect, DirectAddresses, DirectAdmissionFailure, DirectListener, Direction,
    EndpointSocket, Instant, LeaseProfile, ObservedDirectSocket, ProbeTrust, RoutePlan,
    ValidatedGrant,
};
use crate::fleet::{
    job::RoutePolicy,
    route_strategy::{DirectFailure, FailureAction, RoutePhase, RoutePreference},
};
use anyhow::{Result, ensure};

pub enum Attempt {
    Pending(Box<PendingDirect>),
    Retired(RetiredDirect),
}

/// The authenticated carrier is private; only the original setup owner may adopt it.
pub struct PendingDirect {
    plan: RoutePlan,
    connection: Option<AuthenticatedDirect>,
}

impl PendingDirect {
    pub fn role(&self) -> Direction {
        self.connection.as_ref().expect("pending connection").0.role
    }
    pub fn grant_digest(&self) -> [u8; 32] {
        self.connection
            .as_ref()
            .expect("pending connection")
            .0
            .grant
            .digest()
    }
    pub fn deadline(&self) -> Instant {
        self.plan.deadline()
    }

    pub(in crate::fleet) fn into_link(mut self) -> super::FleetLink {
        super::FleetLink::direct(self.connection.take().expect("pending connection"))
    }
}

impl Drop for PendingDirect {
    fn drop(&mut self) {
        if let Some(connection) = &self.connection {
            connection.0.endpoint.close(0u32.into(), b"");
        }
    }
}

/// Evidence that this exclusive attempt ended without exporting any DATA
/// carrier. Quinn has drained this endpoint's connections within the original
/// deadline. The peer's state and OS socket lifetime are not implied.
pub struct RetiredDirect {
    plan: RoutePlan,
    grant_digest: [u8; 32],
    reason: Retirement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retirement {
    SourceConnectivityFailure,
    TargetNoIncomingAtCutoff,
}

impl RetiredDirect {
    pub fn reason(&self) -> Retirement {
        self.reason
    }
    pub fn grant_digest(&self) -> [u8; 32] {
        self.grant_digest
    }
    pub fn deadline(&self) -> Instant {
        self.plan.deadline()
    }
}

fn check(plan: &RoutePlan, grant: &ValidatedGrant) -> Result<()> {
    ensure!(
        plan.preference() == RoutePreference::Auto && plan.direct_until().is_some(),
        "one-shot carrier attempt requires an Auto probe plan"
    );
    ensure!(
        grant.job().route == RoutePolicy::DirectPreferred
            && grant.lease_profile() == LeaseProfile::SingleOwner,
        "one-shot carrier attempt requires a DirectPreferred SingleOwner grant"
    );
    Ok(())
}

async fn retired_within(endpoint: quinn::Endpoint, deadline: Instant) -> bool {
    endpoint.close(0u32.into(), b"");
    tokio::time::timeout_at(deadline, endpoint.wait_idle())
        .await
        .is_ok()
        && Instant::now() < deadline
}

/// The plan and observed socket are consumed even when the dial is refused.
pub async fn probe_source(
    plan: RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    socket: ObservedDirectSocket,
) -> Result<Attempt> {
    probe_source_as(
        plan,
        addresses,
        server_name,
        trust,
        grant,
        socket,
        Direction::SourceToTarget,
    )
    .await
}

pub async fn probe_source_as(
    plan: RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    socket: ObservedDirectSocket,
    role: Direction,
) -> Result<Attempt> {
    check(&plan, grant)?;
    let endpoint = EndpointSocket::Observed(socket.into_quic_socket(&plan, addresses)?).client()?;
    let socket = EndpointSocket::PreparedClient(endpoint.clone());
    match super::dial_pending_as(&plan, addresses, server_name, trust, grant, socket, role).await {
        Ok(connection) => Ok(Attempt::Pending(Box::new(PendingDirect {
            plan,
            connection: Some(connection),
        }))),
        Err(error) => {
            let failure = DirectFailure::classify(&error);
            if failure == DirectFailure::ProbeTimedOut
                && plan.classify_direct_failure(RoutePhase::ProbeOnly, failure)
                    == FailureAction::RelayBeforeData
            {
                if !retired_within(endpoint, plan.deadline()).await {
                    return Err(
                        error.context("QUIC endpoint drain exceeded original route deadline")
                    );
                }
                Ok(Attempt::Retired(RetiredDirect {
                    plan,
                    grant_digest: grant.digest(),
                    reason: Retirement::SourceConnectivityFailure,
                }))
            } else {
                Err(error)
            }
        }
    }
}

/// An accepted Incoming, a closed listener, a bad pin, or an incomplete
/// authenticated grant cannot produce a target retirement record.
pub async fn probe_target(
    plan: RoutePlan,
    addresses: DirectAddresses,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    socket: ObservedDirectSocket,
) -> Result<Attempt> {
    probe_target_as(
        plan,
        addresses,
        trust,
        grant,
        socket,
        Direction::TargetToSource,
    )
    .await
}

pub async fn probe_target_as(
    plan: RoutePlan,
    addresses: DirectAddresses,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    socket: ObservedDirectSocket,
    role: Direction,
) -> Result<Attempt> {
    check(&plan, grant)?;
    let listener = DirectListener::bind_observed(&plan, addresses, trust, grant, socket)?;
    let endpoint = listener.listener.endpoint.clone();
    match listener.accept_pending_as(role).await {
        Ok(connection) => Ok(Attempt::Pending(Box::new(PendingDirect {
            plan,
            connection: Some(connection),
        }))),
        Err(error)
            if error.downcast_ref::<DirectAdmissionFailure>()
                == Some(&DirectAdmissionFailure::ListenerIdle)
                && Instant::now() < plan.deadline() =>
        {
            if !retired_within(endpoint, plan.deadline()).await {
                return Err(error.context("QUIC endpoint drain exceeded original route deadline"));
            }
            Ok(Attempt::Retired(RetiredDirect {
                plan,
                grant_digest: grant.digest(),
                reason: Retirement::TargetNoIncomingAtCutoff,
            }))
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "quic_direct_owner_tests.rs"]
mod tests;
