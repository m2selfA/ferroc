//! Loopback-only mTLS reachability probe. Not a Fleet DATA owner or route grant.
use super::route_strategy::{DirectAdmissionFailure, RoutePlan};
use anyhow::{Context, Result, ensure};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::{
    CertificateError, DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};
use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::time::{Instant, timeout_at};

const ALPN: &[u8] = b"ferroc-fleet-probe/1";

enum EndpointSocket {
    Bind(SocketAddr),
    Observed(std::net::UdpSocket),
    PreparedClient(quinn::Endpoint),
}

impl EndpointSocket {
    fn client(self) -> std::io::Result<quinn::Endpoint> {
        match self {
            Self::Bind(addr) => quinn::Endpoint::client(addr),
            Self::Observed(socket) => Self::adopt(socket, None),
            Self::PreparedClient(endpoint) => Ok(endpoint),
        }
    }

    fn server(self, config: quinn::ServerConfig) -> std::io::Result<quinn::Endpoint> {
        match self {
            Self::Bind(addr) => quinn::Endpoint::server(config, addr),
            Self::Observed(socket) => Self::adopt(socket, Some(config)),
            Self::PreparedClient(_) => Err(std::io::Error::other("client endpoint cannot listen")),
        }
    }

    fn adopt(
        socket: std::net::UdpSocket,
        config: Option<quinn::ServerConfig>,
    ) -> std::io::Result<quinn::Endpoint> {
        let runtime = quinn::default_runtime()
            .ok_or_else(|| std::io::Error::other("no async runtime found"))?;
        quinn::Endpoint::new(quinn::EndpointConfig::default(), config, socket, runtime)
    }
}

// Hold the one endpoint until the current phase hands it to the next owner.
// On error or cancellation, disable that endpoint without waiting for UDP drain.
struct AttemptEndpoint(Option<quinn::Endpoint>);

impl AttemptEndpoint {
    fn new(endpoint: quinn::Endpoint) -> Self {
        Self(Some(endpoint))
    }
    fn get(&self) -> &quinn::Endpoint {
        self.0.as_ref().expect("active endpoint")
    }
    fn take(&mut self) -> quinn::Endpoint {
        self.0.take().expect("active endpoint")
    }
}

impl Drop for AttemptEndpoint {
    fn drop(&mut self) {
        if let Some(endpoint) = self.0.take() {
            endpoint.close(0u32.into(), b"");
        }
    }
}

/// Explicit local certificate material; intentionally no default trust store.
/// Construct independently on each side, with the expected peer leaf pinned.
pub struct ProbeTrust {
    pub local_chain: Vec<CertificateDer<'static>>,
    pub local_key: PrivateKeyDer<'static>,
    pub peer_roots: RootCertStore,
    pub peer_leaf_sha256: [u8; 32],
}

fn bounded_transport(streams: u8, window: u32) -> Arc<quinn::TransportConfig> {
    let mut config = quinn::TransportConfig::default();
    config.max_concurrent_uni_streams(0u8.into());
    config.max_concurrent_bidi_streams(streams.into());
    config.stream_receive_window(window.into());
    config.receive_window(window.into());
    config.send_window(u64::from(window));
    Arc::new(config)
}

#[derive(Debug)]
struct PinnedServer {
    webpki: Arc<WebPkiServerVerifier>,
    pin: [u8; 32],
    verification_started: Arc<AtomicBool>,
}
impl ServerCertVerifier for PinnedServer {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        self.verification_started.store(true, Ordering::Release);
        let valid = self
            .webpki
            .verify_server_cert(leaf, chain, name, ocsp, now)?;
        if <[u8; 32]>::from(Sha256::digest(leaf.as_ref())) != self.pin {
            return Err(CertificateError::ApplicationVerificationFailure.into());
        }
        Ok(valid)
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.webpki.verify_tls12_signature(message, cert, signature)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.webpki.verify_tls13_signature(message, cert, signature)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.webpki.supported_verify_schemes()
    }
}

fn verify_peer(conn: &quinn::Connection, pin: [u8; 32]) -> Result<()> {
    let peer = conn
        .peer_identity()
        .context("QUIC peer certificate missing")?;
    let chain = peer
        .downcast::<Vec<CertificateDer<'static>>>()
        .map_err(|_| anyhow::anyhow!("QUIC peer certificate type"))?;
    let leaf = chain.first().context("QUIC peer leaf missing")?;
    ensure!(
        <[u8; 32]>::from(Sha256::digest(leaf.as_ref())) == pin,
        "QUIC peer leaf pin mismatch"
    );
    Ok(())
}

fn exporter(
    conn: &quinn::Connection,
    marker: &'static [u8],
    binding: &[u8; 32],
) -> Result<[u8; 32]> {
    let mut result = [0u8; 32];
    conn.export_keying_material(&mut result, marker, binding)
        .map_err(|_| anyhow::anyhow!("QUIC TLS exporter unavailable"))?;
    Ok(result)
}

fn require_remote(conn: &quinn::Connection, expected: SocketAddr) -> Result<()> {
    let remote = conn.remote_address();
    ensure!(
        remote.ip() == expected.ip() && (expected.port() == 0 || remote.port() == expected.port()),
        "QUIC peer address mismatch"
    );
    Ok(())
}

fn scope(plan: &RoutePlan, local: SocketAddr) -> Result<Instant> {
    ensure!(local.ip().is_loopback(), "QUIC probe is loopback-only");
    let until = plan
        .direct_until()
        .context("local policy does not permit QUIC probe")?;
    ensure!(Instant::now() < until, "QUIC probe deadline expired");
    Ok(until)
}

/// Holds only a single bounded loopback probe. Cannot accept Fleet records.
pub struct ProbeListener {
    endpoint: quinn::Endpoint,
    until: Instant,
    pin: [u8; 32],
}
impl ProbeListener {
    pub fn bind(plan: &RoutePlan, local: SocketAddr, trust: ProbeTrust) -> Result<Self> {
        Self::bind_for(plan, local, trust, ALPN, 4096)
    }
    fn bind_for(
        plan: &RoutePlan,
        local: SocketAddr,
        trust: ProbeTrust,
        alpn: &[u8],
        window: u32,
    ) -> Result<Self> {
        Self::listen(
            EndpointSocket::Bind(local),
            trust,
            alpn,
            window,
            scope(plan, local)?,
        )
    }

    /// Build one bounded listener for an already-approved direct pair.
    fn listen(
        socket: EndpointSocket,
        trust: ProbeTrust,
        alpn: &[u8],
        window: u32,
        until: Instant,
    ) -> Result<Self> {
        let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
            Arc::new(trust.peer_roots),
            Arc::new(rustls::crypto::ring::default_provider()),
        )
        .build()
        .context("QUIC client trust configuration")?;
        let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_single_cert(trust.local_chain, trust.local_key)?;
        config.alpn_protocols = vec![alpn.to_vec()];
        config.send_tls13_tickets = 0;
        let mut config =
            quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(config)?));
        config
            .transport_config(bounded_transport(1, window))
            .migration(false)
            .max_incoming(1);
        Ok(Self {
            endpoint: socket.server(config)?,
            until,
            pin: trust.peer_leaf_sha256,
        })
    }
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.endpoint.local_addr()?)
    }
    pub async fn accept(self, binding: [u8; 32]) -> Result<()> {
        timeout_at(self.until, async {
            let incoming = self
                .endpoint
                .accept()
                .await
                .context("QUIC listener closed")?;
            let conn = incoming.await.map_err(|error| {
                anyhow::Error::new(error).context("QUIC server handshake failed")
            })?;
            verify_peer(&conn, self.pin)?;
            let (mut tx, mut rx) = conn.accept_bi().await?;
            let mut value = [0; 32];
            rx.read_exact(&mut value).await?;
            ensure!(
                value == exporter(&conn, b"ferroc probe source", &binding)?,
                "QUIC source context mismatch"
            );
            tx.write_all(&exporter(&conn, b"ferroc probe target", &binding)?)
                .await?;
            rx.read_exact(&mut value).await?;
            ensure!(
                value == exporter(&conn, b"ferroc probe confirmed", &binding)?,
                "QUIC confirmation mismatch"
            );
            ensure!(
                rx.read_to_end(0).await?.is_empty(),
                "trailing QUIC probe input"
            );
            tx.finish()?;
            tx.stopped().await?;
            Ok(())
        })
        .await
        .context("QUIC server probe deadline")?
    }
}

/// TLS 1.3 only; both chain/hostname verification and local leaf pin precede
/// probe bytes. The caller supplies a common local context, not a lease.
pub async fn dial(
    plan: &RoutePlan,
    local: SocketAddr,
    peer: SocketAddr,
    server_name: &str,
    trust: ProbeTrust,
    binding: [u8; 32],
) -> Result<()> {
    let until = scope(plan, local)?;
    ensure!(
        local.ip().is_loopback() && peer.ip().is_loopback(),
        "QUIC probe is loopback-only"
    );
    timeout_at(until, async {
        let (_endpoint, conn) = connect_pinned(
            EndpointSocket::Bind(local),
            peer,
            server_name,
            trust,
            ALPN,
            4096,
            until,
        )
        .await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        tx.write_all(&exporter(&conn, b"ferroc probe source", &binding)?)
            .await?;
        let mut value = [0; 32];
        rx.read_exact(&mut value).await?;
        ensure!(
            value == exporter(&conn, b"ferroc probe target", &binding)?,
            "QUIC target context mismatch"
        );
        tx.write_all(&exporter(&conn, b"ferroc probe confirmed", &binding)?)
            .await?;
        tx.finish()?;
        ensure!(
            rx.read_to_end(0).await?.is_empty(),
            "trailing QUIC probe output"
        );
        tx.stopped().await?;
        conn.closed().await;
        Ok(())
    })
    .await
    .context("QUIC client probe deadline")?
}

async fn connect_pinned(
    socket: EndpointSocket,
    peer: SocketAddr,
    server_name: &str,
    trust: ProbeTrust,
    alpn: &[u8],
    window: u32,
    until: Instant,
) -> Result<(quinn::Endpoint, quinn::Connection)> {
    ensure!(peer.port() != 0, "QUIC peer port required");
    // Finish server verification, including the pin, before sending a client certificate.
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let webpki =
        WebPkiServerVerifier::builder_with_provider(Arc::new(trust.peer_roots), provider.clone())
            .build()?;
    let verification_started = Arc::new(AtomicBool::new(false));
    let verifier = Arc::new(PinnedServer {
        webpki,
        pin: trust.peer_leaf_sha256,
        verification_started: verification_started.clone(),
    });
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(trust.local_chain, trust.local_key)?;
    config.alpn_protocols = vec![alpn.to_vec()];
    config.resumption = rustls::client::Resumption::disabled();
    let mut config = quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(config)?));
    config.transport_config(bounded_transport(0, window));
    let mut endpoint = AttemptEndpoint::new(socket.client()?);
    let connecting = endpoint.get().connect_with(config, peer, server_name)?;
    let result = timeout_at(until, connecting).await;
    let (error, timed_out) = match result {
        Ok(Ok(conn)) => {
            verify_peer(&conn, trust.peer_leaf_sha256)
                .context(DirectAdmissionFailure::AuthenticationRejected)?;
            return Ok((endpoint.take(), conn));
        }
        Ok(Err(error)) => {
            let timed_out = matches!(error, quinn::ConnectionError::TimedOut);
            (
                anyhow::Error::new(error).context("QUIC client handshake failed"),
                timed_out,
            )
        }
        Err(elapsed) => (
            anyhow::Error::new(elapsed).context("QUIC client handshake deadline"),
            true,
        ),
    };
    // This flag records local certificate verification, not packet reachability.
    // Timeouts after verification starts are deliberately ineligible for fallback.
    if timed_out && !verification_started.load(Ordering::Acquire) {
        Err(error.context(DirectAdmissionFailure::ProbeTimedOut))
    } else {
        Err(error)
    }
}

#[path = "quic_data.rs"]
mod data;
// Used by the ignored two-host carrier-direction fixture.
#[allow(unused_imports)]
pub(crate) use data::dial_direct_as;
pub(crate) use data::dial_direct_observed_as;
pub(super) use data::{AuthenticatedDirect, QuicFrameReader};
pub use data::{DirectListener, dial_direct, dial_direct_observed, direct_owner};

#[cfg(test)]
#[path = "quic_probe_tests.rs"]
pub(crate) mod tests;
