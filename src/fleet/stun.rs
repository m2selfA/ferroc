//! Minimal STUN (RFC 5389) binding observation for candidate discovery.
//!
//! This only *observes* the address a server sees for us. It mints no route,
//! approves no peer and is not a substitute for the TLS pin or the grant.
use anyhow::{Context, Result, ensure};
use rand_core::{OsRng, RngCore};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;
use tokio::net::UdpSocket;

const MAGIC: u32 = 0x2112_a442;
const BINDING_REQUEST: u16 = 0x0001;
const BINDING_SUCCESS: u16 = 0x0101;
const ATTR_MAPPED: u16 = 0x0001;
const ATTR_XOR_MAPPED: u16 = 0x0020;
const HEADER: usize = 20;

fn xor_port(port: u16) -> u16 {
    port ^ ((MAGIC >> 16) as u16)
}

fn xor_ip(ip: Ipv4Addr) -> Ipv4Addr {
    let raw = u32::from(ip) ^ MAGIC;
    Ipv4Addr::from(raw)
}

/// A 20-byte binding request: no attributes, no authentication.
pub fn binding_request(txid: [u8; 12]) -> [u8; HEADER] {
    let mut out = [0u8; HEADER];
    out[0..2].copy_from_slice(&BINDING_REQUEST.to_be_bytes());
    out[2..4].copy_from_slice(&0u16.to_be_bytes());
    out[4..8].copy_from_slice(&MAGIC.to_be_bytes());
    out[8..20].copy_from_slice(&txid);
    out
}

fn ipv4_attr(body: &[u8]) -> Result<SocketAddr> {
    ensure!(body.len() >= 8, "short STUN address attribute");
    ensure!(body[1] == 0x01, "unsupported STUN address family");
    let port = u16::from_be_bytes([body[2], body[3]]);
    let raw = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
    Ok(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::from(raw), port)))
}

/// Parse a binding success response and return the observed address.
///
/// Strict on purpose: wrong cookie, echoed transaction id, message type,
/// attribute length or address family are all rejected rather than guessed.
pub fn parse_binding_response(buf: &[u8], expect: [u8; 12]) -> Result<SocketAddr> {
    ensure!(buf.len() >= HEADER, "short STUN response");
    let kind = u16::from_be_bytes([buf[0], buf[1]]);
    let declared = usize::from(u16::from_be_bytes([buf[2], buf[3]]));
    ensure!(kind == BINDING_SUCCESS, "unexpected STUN message type");
    ensure!(
        u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) == MAGIC,
        "wrong STUN magic cookie"
    );
    ensure!(buf[8..20] == expect, "STUN transaction id mismatch");
    ensure!(declared % 4 == 0, "misaligned STUN body");
    ensure!(declared <= buf.len() - HEADER, "truncated STUN body");
    let body = &buf[HEADER..HEADER + declared];
    let mut offset = 0;
    let mut mapped = None;
    let mut xor_mapped = None;
    while offset + 4 <= body.len() {
        let attr = u16::from_be_bytes([body[offset], body[offset + 1]]);
        let len = usize::from(u16::from_be_bytes([body[offset + 2], body[offset + 3]]));
        let start = offset + 4;
        ensure!(start + len <= body.len(), "STUN attribute overruns body");
        let value = &body[start..start + len];
        match attr {
            ATTR_XOR_MAPPED => {
                let plain = ipv4_attr(value)?;
                let port = xor_port(plain.port());
                let ip = match plain.ip() {
                    IpAddr::V4(v4) => xor_ip(v4),
                    IpAddr::V6(_) => anyhow::bail!("unexpected STUN family"),
                };
                xor_mapped = Some(SocketAddr::V4(SocketAddrV4::new(ip, port)));
            }
            ATTR_MAPPED => mapped = Some(ipv4_attr(value)?),
            _ => {}
        }
        offset = start + len + ((4 - len % 4) % 4);
    }
    xor_mapped
        .or(mapped)
        .context("STUN response carried no mapped address")
}

/// Same as [observe_reflexive] but keeps the caller's socket, so the NAT
/// mapping it creates can be reused (a punch probe needs exactly that).
pub async fn observe_on(
    socket: &UdpSocket,
    server: SocketAddr,
    budget: Duration,
) -> Result<SocketAddr> {
    ensure!(
        (Duration::from_millis(50)..=Duration::from_secs(10)).contains(&budget),
        "invalid STUN budget"
    );
    let mut txid = [0u8; 12];
    OsRng.fill_bytes(&mut txid);
    socket
        .send_to(&binding_request(txid), server)
        .await
        .context("STUN send failed")?;
    let mut buffer = [0u8; 512];
    let (len, from) = tokio::time::timeout(budget, socket.recv_from(&mut buffer))
        .await
        .context("STUN observation deadline")?
        .context("STUN receive failed")?;
    ensure!(from == server, "STUN reply from an unapproved server");
    parse_binding_response(&buffer[..len], txid)
}

/// Ask `server` what address it sees for us. One request, one bounded wait.
pub async fn observe_reflexive(
    local: SocketAddr,
    server: SocketAddr,
    budget: Duration,
) -> Result<SocketAddr> {
    ensure!(local.is_ipv4(), "STUN observation supports IPv4 only");
    ensure!(
        (Duration::from_millis(50)..=Duration::from_secs(10)).contains(&budget),
        "invalid STUN budget"
    );
    let mut txid = [0u8; 12];
    OsRng.fill_bytes(&mut txid);
    let socket = UdpSocket::bind(local).await.context("STUN bind failed")?;
    socket
        .send_to(&binding_request(txid), server)
        .await
        .context("STUN send failed")?;
    let mut buffer = [0u8; 512];
    let (len, from) = tokio::time::timeout(budget, socket.recv_from(&mut buffer))
        .await
        .context("STUN observation deadline")?
        .context("STUN receive failed")?;
    ensure!(from == server, "STUN reply from an unapproved server");
    parse_binding_response(&buffer[..len], txid)
}

/// Owns the original UDP socket used for one local observation. This is
/// neither a peer claim nor a route permit. Do not use the observed address as
/// proof that this mapping works for a different destination.
#[cfg(feature = "fleet-quic")]
pub struct ObservedDirectSocket {
    socket: UdpSocket,
    observation_id: uuid::Uuid,
    scope: super::route_strategy::DirectAddresses,
    mapped: SocketAddr,
}

#[cfg(feature = "fleet-quic")]
impl ObservedDirectSocket {
    /// Bind and observe within the original plan's probe cutoff. The caller
    /// supplies a locally approved STUN server, not an address from the wire.
    pub async fn observe(
        plan: &super::route_strategy::RoutePlan,
        local: SocketAddr,
        server: SocketAddr,
    ) -> Result<Self> {
        use tokio::time::{Instant, timeout_at};
        ensure!(
            local.is_ipv4() && server.is_ipv4() && server.port() != 0,
            "direct socket observation requires IPv4 and a STUN server port"
        );
        let scope = plan.approve_direct_addresses(local, server)?;
        let until = plan.require_direct_addresses(scope)?;
        let limit = Duration::from_secs(10);
        let (socket, mapped) = timeout_at(until.min(Instant::now() + limit), async {
            let socket = UdpSocket::bind(local).await.context("STUN bind failed")?;
            let mapped = observe_on(&socket, server, limit).await?;
            Ok::<_, anyhow::Error>((socket, mapped))
        })
        .await
        .context("direct socket observation deadline")??;
        ensure!(
            mapped.is_ipv4() && super::route_strategy::unicast(mapped.ip()) && mapped.port() != 0,
            "STUN returned an unusable direct mapping"
        );
        let scope = plan.approve_direct_addresses(socket.local_addr()?, server)?;
        Ok(Self {
            socket,
            observation_id: uuid::Uuid::new_v4(),
            scope,
            mapped,
        })
    }

    pub(super) fn observation_id(&self) -> uuid::Uuid {
        self.observation_id
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.scope.local()
    }

    pub fn observation(&self) -> (SocketAddr, SocketAddr) {
        (self.scope.peer(), self.mapped)
    }

    pub(super) fn into_quic_socket(
        self,
        plan: &super::route_strategy::RoutePlan,
        addresses: super::route_strategy::DirectAddresses,
    ) -> Result<std::net::UdpSocket> {
        plan.require_direct_addresses(self.scope)?;
        plan.require_direct_addresses(addresses)?;
        ensure!(
            addresses.local() == self.local_addr(),
            "direct approval differs from observed local socket"
        );
        Ok(self.socket.into_std()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn txid() -> [u8; 12] {
        [0x11; 12]
    }

    fn response(txid: [u8; 12], attr: u16, body: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; HEADER];
        out[0..2].copy_from_slice(&BINDING_SUCCESS.to_be_bytes());
        let mut payload = vec![0u8; 4];
        payload[0..2].copy_from_slice(&attr.to_be_bytes());
        payload[2..4].copy_from_slice(&(body.len() as u16).to_be_bytes());
        payload.extend_from_slice(body);
        while !payload.len().is_multiple_of(4) {
            payload.push(0);
        }
        out[2..4].copy_from_slice(&(payload.len() as u16).to_be_bytes());
        out[4..8].copy_from_slice(&MAGIC.to_be_bytes());
        out[8..20].copy_from_slice(&txid);
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn request_is_a_bare_binding_probe() {
        let request = binding_request(txid());
        assert_eq!(request.len(), 20);
        assert_eq!(&request[0..2], &[0x00, 0x01]);
        assert_eq!(&request[2..4], &[0x00, 0x00]);
        assert_eq!(&request[4..8], &MAGIC.to_be_bytes());
        assert_eq!(&request[8..20], &txid());
    }

    #[test]
    fn xor_mapped_address_matches_an_independently_computed_vector() {
        // 192.0.2.1:32853 -> xport 0xa147, xaddr 0xe112a643 (computed by hand).
        assert_eq!(xor_port(32853), 0xa147);
        assert_eq!(
            xor_ip(Ipv4Addr::new(192, 0, 2, 1)),
            Ipv4Addr::new(225, 18, 166, 67)
        );
        let body = [0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43];
        let parsed =
            parse_binding_response(&response(txid(), ATTR_XOR_MAPPED, &body), txid()).unwrap();
        assert_eq!(parsed, "192.0.2.1:32853".parse().unwrap());
    }

    #[test]
    fn plain_mapped_address_is_accepted_as_a_fallback() {
        let body = [0x00, 0x01, 0x80, 0x55, 192, 0, 2, 1];
        let parsed = parse_binding_response(&response(txid(), ATTR_MAPPED, &body), txid()).unwrap();
        assert_eq!(parsed, "192.0.2.1:32853".parse().unwrap());
    }

    #[test]
    fn malformed_or_mismatched_responses_are_rejected() {
        let body = [0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43];
        let good = response(txid(), ATTR_XOR_MAPPED, &body);

        let mut wrong_txid = good.clone();
        wrong_txid[8] ^= 0xff;
        assert!(parse_binding_response(&wrong_txid, txid()).is_err());

        let mut wrong_cookie = good.clone();
        wrong_cookie[4] ^= 0xff;
        assert!(parse_binding_response(&wrong_cookie, txid()).is_err());

        let mut wrong_type = good.clone();
        wrong_type[1] = 0x02;
        assert!(parse_binding_response(&wrong_type, txid()).is_err());

        let mut ipv6 = good.clone();
        ipv6[HEADER + 5] = 0x02;
        assert!(parse_binding_response(&ipv6, txid()).is_err());

        let mut truncated = good.clone();
        truncated[2..4].copy_from_slice(&64u16.to_be_bytes());
        assert!(parse_binding_response(&truncated, txid()).is_err());

        assert!(parse_binding_response(&good[..12], txid()).is_err());
        assert!(parse_binding_response(&response(txid(), 0x8022, &[]), txid()).is_err());
    }

    #[test]
    fn observation_budget_must_be_bounded() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for budget in [Duration::from_millis(10), Duration::from_secs(11)] {
            let result = runtime.block_on(observe_reflexive(
                "127.0.0.1:0".parse().unwrap(),
                "127.0.0.1:9".parse().unwrap(),
                budget,
            ));
            assert!(result.is_err());
        }
    }
}
