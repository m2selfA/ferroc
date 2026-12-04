//! Signed direct-candidate claims.
//!
//! A peer may tell us "STUN server S sees you as address A". We accept that only
//! when the claim is signed by the peer's pinned identity key, is fresh, binds to
//! this session, and agrees with our own observation from the same server.
//! A verified claim approves nothing by itself: it still has to pass
//! `RoutePlan::approve_direct_addresses` on this host.
use crate::fleet::protocol::Direction;
use anyhow::{Result, ensure};
use ring::signature::{ED25519, UnparsedPublicKey};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr};

const DOMAIN: &[u8] = b"ferroc:fleet:direct-candidate:v1\0";
/// A claim older than this is stale, and one dated further into the future than
/// this is not trusted: both are rejected rather than clamped.
pub const MAX_SKEW_MS: u64 = 120_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectClaim {
    server: SocketAddr,
    observed: SocketAddr,
    issued_ms: u64,
    expires_ms: u64,
}

fn ipv4(addr: SocketAddr) -> Result<[u8; 4]> {
    match addr.ip() {
        IpAddr::V4(v4) => Ok(v4.octets()),
        IpAddr::V6(_) => anyhow::bail!("direct candidate claims are IPv4 only"),
    }
}

impl DirectClaim {
    pub fn new(
        server: SocketAddr,
        observed: SocketAddr,
        issued_ms: u64,
        expires_ms: u64,
    ) -> Result<Self> {
        ensure!(
            server.is_ipv4() && observed.is_ipv4(),
            "IPv4 candidates only"
        );
        ensure!(server.port() != 0, "candidate server needs a port");
        ensure!(issued_ms < expires_ms, "candidate claim window is empty");
        ensure!(
            expires_ms - issued_ms <= 600_000,
            "candidate claim window is too long"
        );
        Ok(Self {
            server,
            observed,
            issued_ms,
            expires_ms,
        })
    }

    pub fn server(&self) -> SocketAddr {
        self.server
    }

    pub fn observed(&self) -> SocketAddr {
        self.observed
    }

    #[cfg(feature = "fleet-quic")]
    pub(super) fn live_window(&self) -> Result<(u64, u64)> {
        ensure!(
            super::route_strategy::unicast(self.server.ip())
                && super::route_strategy::unicast(self.observed.ip())
                && self.observed.port() != 0,
            "candidate requires concrete unicast addresses and ports"
        );
        Ok((self.issued_ms, self.expires_ms))
    }

    /// Canonical bytes a peer signs. The session digest prevents transplanting a
    /// claim from one authenticated session into another.
    pub fn signed_bytes(&self, signer: Direction, session: &[u8; 32]) -> Result<Vec<u8>> {
        let mut out = DOMAIN.to_vec();
        out.push(signer as u8);
        out.extend_from_slice(&ipv4(self.server)?);
        out.extend_from_slice(&self.server.port().to_be_bytes());
        out.extend_from_slice(&ipv4(self.observed)?);
        out.extend_from_slice(&self.observed.port().to_be_bytes());
        out.extend_from_slice(&self.issued_ms.to_be_bytes());
        out.extend_from_slice(&self.expires_ms.to_be_bytes());
        out.extend_from_slice(session);
        Ok(out)
    }

    /// Freshness only; the caller supplies "now" from its own trusted anchor.
    pub fn validate_at(&self, now_ms: u64) -> Result<()> {
        ensure!(
            now_ms.saturating_add(MAX_SKEW_MS) >= self.issued_ms,
            "candidate claim is from the future"
        );
        ensure!(now_ms <= self.expires_ms, "candidate claim expired");
        Ok(())
    }

    /// Verify a peer's signature over this claim for this session.
    pub fn verify(
        &self,
        peer_key: &[u8; 32],
        signer: Direction,
        session: &[u8; 32],
        signature: &[u8; 64],
    ) -> Result<()> {
        let bytes = self.signed_bytes(signer, session)?;
        UnparsedPublicKey::new(&ED25519, peer_key)
            .verify(&bytes, signature)
            .map_err(|_| anyhow::anyhow!("direct candidate signature invalid"))
    }

    /// A peer claiming "server S sees you as A" must agree with what S told us.
    pub fn agrees_with_own_observation(&self, own: &[(SocketAddr, SocketAddr)]) -> Result<()> {
        let matching = own
            .iter()
            .any(|(server, observed)| *server == self.server && *observed == self.observed);
        ensure!(
            matching,
            "candidate claim contradicts our own observation from {} ",
            self.server
        );
        Ok(())
    }
}

/// Closed signing request: the claim, the signer's role, the session digest and
/// the identity that must be signing. Never an arbitrary caller buffer.
pub struct SigningMessage<'a> {
    pub claim: &'a DirectClaim,
    pub role: Direction,
    pub session: &'a [u8; 32],
    pub expected_identity: &'a [u8; 32],
}

impl SigningMessage<'_> {
    #[cfg(any(feature = "fleet-quic", test))]
    pub(super) fn identity_and_bytes(&self) -> Result<([u8; 32], Vec<u8>)> {
        Ok((
            *self.expected_identity,
            self.claim.signed_bytes(self.role, self.session)?,
        ))
    }
}

/// Bind a claim to the authenticated session bytes (the same bytes both roles
/// already sign). Only this digest enters the claim signature.
pub fn session_digest(auth_bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"ferroc:fleet:direct-candidate-session:v1\0");
    hasher.update(auth_bytes);
    hasher.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn keypair(seed: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
    }

    fn claim() -> DirectClaim {
        DirectClaim::new(
            "10.100.11.1:3478".parse().unwrap(),
            "10.100.9.114:60943".parse().unwrap(),
            1_000,
            61_000,
        )
        .unwrap()
    }

    fn sign(key: &Ed25519KeyPair, c: &DirectClaim, role: Direction, session: [u8; 32]) -> [u8; 64] {
        let mut out = [0u8; 64];
        out.copy_from_slice(key.sign(&c.signed_bytes(role, &session).unwrap()).as_ref());
        out
    }

    #[test]
    fn signed_claim_verifies_for_the_session_and_role_it_was_made_for() {
        let key = keypair(7);
        let session = [3u8; 32];
        let c = claim();
        let signature = sign(&key, &c, Direction::SourceToTarget, session);
        c.verify(
            key.public_key().as_ref().try_into().unwrap(),
            Direction::SourceToTarget,
            &session,
            &signature,
        )
        .unwrap();
        let _ = SystemRandom::new();
    }

    #[test]
    fn tampering_another_session_role_or_key_is_rejected() {
        let key = keypair(9);
        let other = keypair(11);
        let session = [5u8; 32];
        let c = claim();
        let signature = sign(&key, &c, Direction::SourceToTarget, session);
        let public: [u8; 32] = key.public_key().as_ref().try_into().unwrap();

        let mut tampered = c;
        tampered.observed = "10.100.9.114:60944".parse().unwrap();
        assert!(
            tampered
                .verify(&public, Direction::SourceToTarget, &session, &signature)
                .is_err()
        );
        assert!(
            c.verify(&public, Direction::TargetToSource, &session, &signature)
                .is_err()
        );
        assert!(
            c.verify(&public, Direction::SourceToTarget, &[6u8; 32], &signature)
                .is_err()
        );
        let other_public: [u8; 32] = other.public_key().as_ref().try_into().unwrap();
        assert!(
            c.verify(
                &other_public,
                Direction::SourceToTarget,
                &session,
                &signature
            )
            .is_err()
        );
    }

    #[test]
    fn windows_and_skew_are_enforced() {
        let c = claim();
        assert!(c.validate_at(1_000).is_ok());
        assert!(c.validate_at(61_000).is_ok());
        assert!(c.validate_at(61_001).is_err(), "expired claim accepted");
        let ahead = DirectClaim::new(
            "10.100.11.1:3478".parse().unwrap(),
            "10.100.9.114:60943".parse().unwrap(),
            10_000_000,
            10_060_000,
        )
        .unwrap();
        assert!(
            ahead.validate_at(1_000).is_err(),
            "future-dated claim accepted"
        );
        // Within the tolerated skew, a claim issued "just now" is still usable;
        // past the expiry it is not, whatever the skew.
        assert!(c.validate_at(0).is_ok(), "skew tolerance too strict");
        assert!(
            c.validate_at(61_000 + MAX_SKEW_MS).is_err(),
            "skew must not extend expiry"
        );
        assert!(
            DirectClaim::new(
                "10.0.0.1:3478".parse().unwrap(),
                "10.0.0.2:1".parse().unwrap(),
                5,
                5
            )
            .is_err()
        );
        assert!(
            DirectClaim::new(
                "10.0.0.1:3478".parse().unwrap(),
                "10.0.0.2:1".parse().unwrap(),
                0,
                700_000
            )
            .is_err()
        );
        assert!(
            DirectClaim::new(
                "[::1]:3478".parse().unwrap(),
                "10.0.0.2:1".parse().unwrap(),
                0,
                1_000
            )
            .is_err()
        );
    }

    #[test]
    fn claim_must_agree_with_our_own_observation_from_the_same_server() {
        let c = claim();
        let own = vec![(c.server(), "10.100.9.114:60943".parse().unwrap())];
        c.agrees_with_own_observation(&own).unwrap();
        let same_server_other_port = vec![(c.server(), "10.100.9.114:60944".parse().unwrap())];
        assert!(
            c.agrees_with_own_observation(&same_server_other_port)
                .is_err()
        );
        let other_server = vec![(
            "10.100.11.2:3478".parse().unwrap(),
            "10.100.9.114:60943".parse().unwrap(),
        )];
        assert!(c.agrees_with_own_observation(&other_server).is_err());
        assert!(c.agrees_with_own_observation(&[]).is_err());
    }

    #[test]
    fn production_identity_signer_round_trips_a_claim() {
        use crate::fleet::auth::IdentityKey;
        let signer = IdentityKey::from_test_seed([0x31; 32]);
        let peer = IdentityKey::from_test_seed([0x32; 32]);
        let session = [9u8; 32];
        let c = claim();
        let message = SigningMessage {
            claim: &c,
            role: Direction::SourceToTarget,
            session: &session,
            expected_identity: &signer.public(),
        };
        let signature = signer.sign_candidate_claim(&message).unwrap();
        c.verify(
            &signer.public(),
            Direction::SourceToTarget,
            &session,
            &signature,
        )
        .unwrap();
        assert!(
            c.verify(
                &peer.public(),
                Direction::SourceToTarget,
                &session,
                &signature
            )
            .is_err(),
            "a different identity must not verify"
        );
        let wrong_role = SigningMessage {
            claim: &c,
            role: Direction::TargetToSource,
            session: &session,
            expected_identity: &signer.public(),
        };
        assert!(
            signer.sign_candidate_claim(&wrong_role).is_ok(),
            "signing a role is allowed; verifying it under the other role is not"
        );
        let wrong_identity = SigningMessage {
            claim: &c,
            role: Direction::SourceToTarget,
            session: &session,
            expected_identity: &peer.public(),
        };
        assert!(
            signer.sign_candidate_claim(&wrong_identity).is_err(),
            "signer must reject a mismatched expected identity"
        );
    }

    #[test]
    fn session_digest_binds_the_authenticated_bytes() {
        let a = session_digest(b"auth-bytes");
        let b = session_digest(b"auth-bytes");
        let c = session_digest(b"other-bytes");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
