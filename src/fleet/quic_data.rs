//! Native direct DATA carrier over an explicitly approved address pair. TLS pins + exact grant binding do
//! not replace the independent E2E leased records checked by the file pumps.
#[path = "quic_direct_owner.rs"]
pub mod direct_owner;
#[cfg(test)]
#[path = "quic_frame_tests.rs"]
mod frame_tests;
use super::{
    AttemptEndpoint, EndpointSocket, ProbeListener, ProbeTrust, connect_pinned, exporter,
    require_remote, verify_peer,
};
use crate::fleet::{
    job::{LeaseProfile, ValidatedGrant},
    protocol::{Direction, HEADER_LEN, MAX_FRAME, TAG_LEN},
    relay_io::FleetLink,
    route_strategy::{DirectAddresses, DirectAdmissionFailure, RoutePlan},
    stun::ObservedDirectSocket,
};
use anyhow::{Context, Result, ensure};
use std::net::SocketAddr;
use tokio::time::{Instant, timeout_at};

const ALPN: &[u8] = b"ferroc-fleet-data/1";
const WINDOW: u32 = (8 * (4 + MAX_FRAME)) as u32;
const SOURCE: &[u8] = b"ferroc direct source grant";
const TARGET: &[u8] = b"ferroc direct target grant";
const CONFIRMED: &[u8] = b"ferroc direct source confirm";
const READY: &[u8] = b"ferroc direct target confirm";
const DIALER: &[u8] = b"ferroc direct carrier dialer";
const LISTENER: &[u8] = b"ferroc direct carrier listener";

pub(in crate::fleet) struct DirectParts {
    pub endpoint: quinn::Endpoint,
    pub connection: quinn::Connection,
    pub tx: quinn::SendStream,
    pub rx: quinn::RecvStream,
    pub grant: ValidatedGrant,
    pub role: Direction,
    pub until: Instant,
}
pub(in crate::fleet) struct AuthenticatedDirect(DirectParts);
impl AuthenticatedDirect {
    pub(in crate::fleet) fn into_parts(self) -> DirectParts {
        self.0
    }
}

fn check_grant(grant: &ValidatedGrant) -> Result<()> {
    ensure!(
        grant.job().route.direct_permitted() && grant.lease_profile() == LeaseProfile::SingleOwner,
        "QUIC DATA requires a direct-capable SingleOwner grant"
    );
    Ok(())
}

async fn expect_marker(
    rx: &mut quinn::RecvStream,
    connection: &quinn::Connection,
    label: &'static [u8],
    digest: &[u8; 32],
) -> Result<()> {
    let mut actual = [0; 32];
    rx.read_exact(&mut actual)
        .await
        .context("QUIC DATA marker read failed")?;
    if actual != exporter(connection, label, digest)? {
        return Err(anyhow::anyhow!("QUIC DATA grant confirmation mismatch")
            .context(DirectAdmissionFailure::AuthenticationRejected));
    }
    Ok(())
}

/// Consumed after one accepted connection attempt on a locally approved address pair.
pub struct DirectListener {
    listener: ProbeListener,
    grant: ValidatedGrant,
    deadline: Instant,
    peer: SocketAddr,
}
impl DirectListener {
    pub fn bind(
        plan: &RoutePlan,
        addresses: DirectAddresses,
        trust: ProbeTrust,
        grant: &ValidatedGrant,
    ) -> Result<Self> {
        Self::bind_on(
            plan,
            addresses,
            trust,
            grant,
            EndpointSocket::Bind(addresses.local()),
        )
    }

    /// Consume the socket that made the local observation, keeping the same
    /// address and port. Peer, TLS and grant checks are unchanged.
    pub fn bind_observed(
        plan: &RoutePlan,
        addresses: DirectAddresses,
        trust: ProbeTrust,
        grant: &ValidatedGrant,
        observed: ObservedDirectSocket,
    ) -> Result<Self> {
        let socket = observed.into_quic_socket(plan, addresses)?;
        Self::bind_on(
            plan,
            addresses,
            trust,
            grant,
            EndpointSocket::Observed(socket),
        )
    }

    fn bind_on(
        plan: &RoutePlan,
        addresses: DirectAddresses,
        trust: ProbeTrust,
        grant: &ValidatedGrant,
        socket: EndpointSocket,
    ) -> Result<Self> {
        check_grant(grant)?;
        let until = plan.require_direct_addresses(addresses)?;
        Ok(Self {
            listener: ProbeListener::listen(socket, trust, ALPN, WINDOW, until)?,
            grant: grant.clone(),
            deadline: plan.deadline(),
            peer: addresses.peer(),
        })
    }
    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.listener.local_addr()
    }
    pub async fn accept(self) -> Result<FleetLink> {
        self.accept_as(Direction::TargetToSource).await
    }

    pub(crate) async fn accept_as(self, role: Direction) -> Result<FleetLink> {
        Ok(FleetLink::direct(self.accept_pending_as(role).await?))
    }

    pub(super) async fn accept_pending_as(self, role: Direction) -> Result<AuthenticatedDirect> {
        let ProbeListener {
            endpoint,
            until,
            pin,
        } = self.listener;
        let mut endpoint = AttemptEndpoint::new(endpoint);
        let mut incoming_observed = false;
        timeout_at(until, async {
            let incoming = endpoint
                .get()
                .accept()
                .await
                .context("QUIC DATA listener closed")?;
            incoming_observed = true;
            let connection = incoming
                .await
                .context("QUIC DATA server handshake failed")?;
            require_remote(&connection, self.peer)
                .context(DirectAdmissionFailure::AuthenticationRejected)?;
            verify_peer(&connection, pin)
                .context(DirectAdmissionFailure::AuthenticationRejected)?;
            endpoint.get().set_server_config(None);
            let (mut tx, mut rx) = connection.accept_bi().await?;
            let digest = self.grant.digest();
            expect_marker(&mut rx, &connection, SOURCE, &digest).await?;
            tx.write_all(&exporter(&connection, TARGET, &digest)?)
                .await?;
            expect_marker(&mut rx, &connection, DIALER, &digest).await?;
            tx.write_all(&exporter(&connection, LISTENER, &digest)?)
                .await?;
            expect_marker(&mut rx, &connection, CONFIRMED, &digest).await?;
            tx.write_all(&exporter(&connection, READY, &digest)?)
                .await?;
            Ok(AuthenticatedDirect(DirectParts {
                endpoint: endpoint.take(),
                connection,
                tx,
                rx,
                grant: self.grant,
                role,
                until: self.deadline,
            }))
        })
        .await
        .with_context(|| {
            // These are local accept observations, not evidence about the peer
            // or permission to switch carriers.
            if incoming_observed {
                DirectAdmissionFailure::ListenerAdmissionIncomplete
            } else {
                DirectAdmissionFailure::ListenerIdle
            }
        })
        .context("QUIC DATA accept deadline")?
    }
}

/// Establish direct DATA carrier. This does not open a file, issue a lease,
/// or implement relay fallback. Both roles pass the same locally approved grant.
pub async fn dial_direct(
    plan: &RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
) -> Result<FleetLink> {
    dial_direct_as(
        plan,
        addresses,
        server_name,
        trust,
        grant,
        Direction::SourceToTarget,
    )
    .await
}

pub(crate) async fn dial_direct_as(
    plan: &RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    role: Direction,
) -> Result<FleetLink> {
    dial_on_as(
        plan,
        addresses,
        server_name,
        trust,
        grant,
        EndpointSocket::Bind(addresses.local()),
        role,
    )
    .await
}

/// Dial on the original observed socket. A failed handoff consumes that socket
/// and never silently retries on a freshly bound port.
pub async fn dial_direct_observed(
    plan: &RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    observed: ObservedDirectSocket,
) -> Result<FleetLink> {
    dial_direct_observed_as(
        plan,
        addresses,
        server_name,
        trust,
        grant,
        observed,
        Direction::SourceToTarget,
    )
    .await
}

pub(crate) async fn dial_direct_observed_as(
    plan: &RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    observed: ObservedDirectSocket,
    role: Direction,
) -> Result<FleetLink> {
    let socket = observed.into_quic_socket(plan, addresses)?;
    dial_on_as(
        plan,
        addresses,
        server_name,
        trust,
        grant,
        EndpointSocket::Observed(socket),
        role,
    )
    .await
}

async fn dial_on_as(
    plan: &RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    socket: EndpointSocket,
    role: Direction,
) -> Result<FleetLink> {
    let pending = dial_pending_as(plan, addresses, server_name, trust, grant, socket, role).await?;
    Ok(FleetLink::direct(pending))
}

async fn dial_pending_as(
    plan: &RoutePlan,
    addresses: DirectAddresses,
    server_name: &str,
    trust: ProbeTrust,
    grant: &ValidatedGrant,
    socket: EndpointSocket,
    role: Direction,
) -> Result<AuthenticatedDirect> {
    check_grant(grant)?;
    let until = plan.require_direct_addresses(addresses)?;
    ensure!(addresses.peer().port() != 0, "QUIC DATA peer port required");
    let (endpoint, connection) = connect_pinned(
        socket,
        addresses.peer(),
        server_name,
        trust,
        ALPN,
        WINDOW,
        until,
    )
    .await?;
    let mut endpoint = AttemptEndpoint::new(endpoint);
    timeout_at(until, async {
        let (mut tx, mut rx) = connection.open_bi().await?;
        let digest = grant.digest();
        tx.write_all(&exporter(&connection, SOURCE, &digest)?)
            .await?;
        expect_marker(&mut rx, &connection, TARGET, &digest).await?;
        tx.write_all(&exporter(&connection, DIALER, &digest)?)
            .await?;
        expect_marker(&mut rx, &connection, LISTENER, &digest).await?;
        tx.write_all(&exporter(&connection, CONFIRMED, &digest)?)
            .await?;
        expect_marker(&mut rx, &connection, READY, &digest).await?;
        Ok(AuthenticatedDirect(DirectParts {
            endpoint: endpoint.take(),
            connection,
            tx,
            rx,
            grant: grant.clone(),
            role,
            until: plan.deadline(),
        }))
    })
    .await
    .context("QUIC DATA grant confirmation deadline")?
}

pub(in crate::fleet) struct QuicFrameReader {
    stream: quinn::RecvStream,
    prefix: [u8; 4],
    prefix_read: usize,
    frame: Vec<u8>,
    frame_read: usize,
}

impl QuicFrameReader {
    pub(in crate::fleet) fn new(stream: quinn::RecvStream) -> Self {
        Self {
            stream,
            prefix: [0; 4],
            prefix_read: 0,
            frame: Vec::new(),
            frame_read: 0,
        }
    }
    pub(in crate::fleet) async fn receive(&mut self) -> Result<Vec<u8>> {
        // Quinn read is cancel-safe; keep each completed read in the stream owner.
        // The source pump races this future against a send and may drop it mid-frame.
        while self.prefix_read < self.prefix.len() {
            self.prefix_read += self
                .stream
                .read(&mut self.prefix[self.prefix_read..])
                .await?
                .context("QUIC DATA stream closed while awaiting length")?;
        }
        if self.frame.is_empty() {
            let len = u32::from_be_bytes(self.prefix) as usize;
            ensure!(
                (HEADER_LEN + TAG_LEN..=MAX_FRAME).contains(&len),
                "invalid QUIC DATA record length"
            );
            self.frame.resize(len, 0);
        }
        while self.frame_read < self.frame.len() {
            self.frame_read += self
                .stream
                .read(&mut self.frame[self.frame_read..])
                .await?
                .context("truncated QUIC DATA record")?;
        }
        self.prefix_read = 0;
        self.frame_read = 0;
        Ok(std::mem::take(&mut self.frame))
    }
}
