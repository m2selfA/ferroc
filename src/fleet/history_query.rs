//! Native query-only approval, crypto and confirmed existing-DB observation.
//! No wire router, MCP tool, DATA lease or source/target data-file IO. Protected
//! identity/source-history reads gate local eligibility. Explicit target object
//! approval plus Confirm is required for a same-fence read-only history result.
use super::{
    identity::{EndpointSlot, Fingerprint, IdentityStore},
    job::JobSpec,
    journal::{JobKey, LocalTargetHistory, RemoteAckDelivery},
    source_task_journal::{SourceRemoteHistoryReport, SourceTaskJournal},
};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, Tag, aead::AeadInPlace};
use anyhow::{Result, ensure};
use hkdf::Hkdf;
use rand_core::{OsRng, RngCore};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

pub const HISTORY_QUERY_VERSION: u16 = 1;
/// Explicit native mode with a source-signed acknowledgement of the query result.
pub const HISTORY_QUERY_ACCEPTANCE_VERSION: u16 = 2;
pub const MAX_HISTORY_QUERY_MESSAGE: usize = 8192;
pub const MAX_HISTORY_QUERY_ACTIVE: usize = 4;
pub const MAX_HISTORY_QUERY_HISTORY: usize = 64;
const MAX_CIPHER: usize = 1536;
const READ_COMMAND_V1: &[u8] = b"ferroc:fleet:history-read:v1\0";
const READ_COMMAND_V2: &[u8] = b"ferroc:fleet:history-read:v2\0";
fn read_command(version: u16) -> Result<&'static [u8]> {
    match version {
        HISTORY_QUERY_VERSION => Ok(READ_COMMAND_V1),
        HISTORY_QUERY_ACCEPTANCE_VERSION => Ok(READ_COMMAND_V2),
        _ => anyhow::bail!("unsupported history query version"),
    }
}
#[path = "history_query_owner.rs"]
mod owner;
#[path = "history_query_read.rs"]
pub(crate) mod read;
#[cfg(test)]
pub(crate) use owner::tests::resolver_tests::{
    BackendFixture, backend_fixture, backend_fixture_with_expired_job,
};
pub use owner::{
    AwaitingHistoryResult, CompletedHistoryQuery, HistoryQueryApproval, HistoryQueryScope,
    HistoryReadDescription, HistorySource, PendingHistorySource, PendingHistoryTarget,
    TargetHistoryReadTicket, TargetHistoryReply,
};
pub(crate) use owner::{HistoryWriteGuard, QueryControl};

/// Explicit local peer choice. No serde/profile/time/DB authority from a peer.
#[derive(Clone)]
pub struct HistoryQueryPeer {
    pub device: String,
    pub fingerprint: Fingerprint,
    pub slot: EndpointSlot,
}
/// Native lookup selector, never a wire database selector.
#[derive(Clone, Copy)]
pub enum HistoryTaskSelector {
    Task(Uuid),
    Job { transfer_id: Uuid, file_id: Uuid },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QueryContext {
    fleet: Uuid,
    source_device: [u8; 32],
    target_device: [u8; 32],
    transfer: Uuid,
    file: Uuid,
    job_digest: [u8; 32],
}
impl QueryContext {
    fn from_job(j: &JobSpec) -> Result<Self> {
        j.validate()?;
        Ok(Self {
            fleet: j.fleet_id,
            source_device: j.source_device,
            target_device: j.target_device,
            transfer: j.transfer_id,
            file: j.file_id,
            job_digest: j.digest()?,
        })
    }
    fn shape(&self) -> Result<()> {
        ensure!(
            !self.fleet.is_nil()
                && !self.transfer.is_nil()
                && !self.file.is_nil()
                && self.source_device != [0; 32]
                && self.target_device != [0; 32]
                && self.source_device != self.target_device
                && self.job_digest != [0; 32],
            "invalid history query context"
        );
        Ok(())
    }
    fn append(&self, b: &mut Vec<u8>) {
        b.extend_from_slice(self.fleet.as_bytes());
        b.extend_from_slice(&self.source_device);
        b.extend_from_slice(&self.target_device);
        b.extend_from_slice(self.transfer.as_bytes());
        b.extend_from_slice(self.file.as_bytes());
        b.extend_from_slice(&self.job_digest);
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryOffer {
    version: u16,
    context: QueryContext,
    request_id: Uuid,
    source_scope: Uuid,
    source_identity: [u8; 32],
    target_identity: [u8; 32],
    source_ephemeral: [u8; 32],
    signature: Vec<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryChallenge {
    version: u16,
    offer_digest: [u8; 32],
    target_scope: Uuid,
    nonce: [u8; 32],
    target_ephemeral: [u8; 32],
    signature: Vec<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryConfirm {
    version: u16,
    challenge_digest: [u8; 32],
    ciphertext: Vec<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryResult {
    version: u16,
    challenge_digest: [u8; 32],
    ciphertext: Vec<u8>,
}
macro_rules! codec {
    ($t:ty) => {
        impl $t {
            pub fn encode(&self) -> Result<Vec<u8>> {
                self.shape()?;
                let b = serde_json::to_vec(self)?;
                ensure!(
                    b.len() <= MAX_HISTORY_QUERY_MESSAGE,
                    "history message too large"
                );
                Ok(b)
            }
            pub fn decode(raw: &[u8]) -> Result<Self> {
                ensure!(
                    !raw.is_empty() && raw.len() <= MAX_HISTORY_QUERY_MESSAGE,
                    "invalid history message size"
                );
                let value: Self = serde_json::from_slice(raw)?;
                value.shape()?;
                Ok(value)
            }
        }
    };
}
codec!(HistoryOffer);
codec!(HistoryChallenge);
codec!(HistoryConfirm);
codec!(HistoryResult);
fn supported_version(version: u16) -> bool {
    matches!(
        version,
        HISTORY_QUERY_VERSION | HISTORY_QUERY_ACCEPTANCE_VERSION
    )
}
fn prefix(domain: &[u8], version: u16) -> Vec<u8> {
    let mut b = domain.to_vec();
    b.extend_from_slice(format!(":v{version}\0").as_bytes());
    b.extend_from_slice(&version.to_be_bytes());
    b
}
impl HistoryOffer {
    fn shape(&self) -> Result<()> {
        self.context.shape()?;
        ensure!(
            supported_version(self.version)
                && !self.request_id.is_nil()
                && !self.source_scope.is_nil()
                && self.signature.len() == 64
                && self.source_identity != [0; 32]
                && self.target_identity != [0; 32]
                && self.source_identity != self.target_identity
                && self.source_ephemeral != [0; 32],
            "invalid history offer"
        );
        Ok(())
    }
    fn bytes(&self) -> Result<Vec<u8>> {
        self.shape()?;
        let mut b = prefix(b"ferroc:fleet:history-offer", self.version);
        self.context.append(&mut b);
        b.extend_from_slice(self.request_id.as_bytes());
        b.extend_from_slice(self.source_scope.as_bytes());
        b.extend_from_slice(&self.source_identity);
        b.extend_from_slice(&self.target_identity);
        b.extend_from_slice(&self.source_ephemeral);
        Ok(b)
    }
    fn digest(&self) -> Result<[u8; 32]> {
        let mut b = self.bytes()?;
        b.extend_from_slice(&self.signature);
        Ok(Sha256::digest(b).into())
    }
}
impl HistoryChallenge {
    fn shape(&self) -> Result<()> {
        ensure!(
            supported_version(self.version)
                && !self.target_scope.is_nil()
                && self.nonce != [0; 32]
                && self.target_ephemeral != [0; 32]
                && self.offer_digest != [0; 32]
                && self.signature.len() == 64,
            "invalid history challenge"
        );
        Ok(())
    }
    fn bytes(&self, o: &HistoryOffer) -> Result<Vec<u8>> {
        self.shape()?;
        ensure!(
            self.version == o.version
                && self.offer_digest == o.digest()?
                && self.target_scope != o.source_scope
                && self.target_ephemeral != o.source_ephemeral,
            "history challenge mismatch/reflection"
        );
        let mut b = prefix(b"ferroc:fleet:history-challenge", self.version);
        b.extend_from_slice(&self.offer_digest);
        b.extend_from_slice(self.target_scope.as_bytes());
        b.extend_from_slice(&self.nonce);
        b.extend_from_slice(&self.target_ephemeral);
        Ok(b)
    }
    fn digest(&self, o: &HistoryOffer) -> Result<[u8; 32]> {
        let mut b = self.bytes(o)?;
        b.extend_from_slice(&self.signature);
        Ok(Sha256::digest(b).into())
    }
}
impl HistoryConfirm {
    fn shape(&self) -> Result<()> {
        ensure!(
            supported_version(self.version)
                && self.challenge_digest != [0; 32]
                && self.ciphertext.len() == read_command(self.version)?.len() + 16,
            "invalid history confirm"
        );
        Ok(())
    }
}
impl HistoryResult {
    fn shape(&self) -> Result<()> {
        ensure!(
            supported_version(self.version)
                && self.challenge_digest != [0; 32]
                && (16..=MAX_CIPHER).contains(&self.ciphertext.len()),
            "invalid history result"
        );
        Ok(())
    }
    fn digest(&self) -> Result<[u8; 32]> {
        self.shape()?;
        let mut b = prefix(b"ferroc:fleet:history-result-frame", self.version);
        b.extend_from_slice(&self.challenge_digest);
        b.extend_from_slice(&(self.ciphertext.len() as u32).to_be_bytes());
        b.extend_from_slice(&self.ciphertext);
        Ok(Sha256::digest(b).into())
    }
}
/// A source signature for an explicitly selected v2 query and one result.
/// The receiver supplies the original live context. The proof carries no context,
/// challenge bytes, journal authority or DATA acknowledgement.
#[derive(Clone)]
pub struct HistoryConsumptionProof([u8; 64]);
impl HistoryConsumptionProof {
    pub fn encode(&self) -> [u8; 64] {
        self.0
    }
    pub fn decode(raw: &[u8]) -> Result<Self> {
        Ok(Self(raw.try_into().map_err(|_| {
            anyhow::anyhow!("invalid history consumption proof length")
        })?))
    }
}
pub(super) struct ResultAcceptance {
    source_identity: [u8; 32],
    offer_digest: [u8; 32],
    challenge_digest: [u8; 32],
    result_digest: [u8; 32],
    nonce_digest: [u8; 32],
}
impl ResultAcceptance {
    fn new(offer: &HistoryOffer, result: &HistoryResult, nonce: &[u8; 32]) -> Result<Self> {
        ensure!(
            offer.version == HISTORY_QUERY_ACCEPTANCE_VERSION
                && result.version == offer.version
                && nonce != &[0; 32],
            "invalid history acceptance context"
        );
        Ok(Self {
            source_identity: offer.source_identity,
            offer_digest: offer.digest()?,
            challenge_digest: result.challenge_digest,
            result_digest: result.digest()?,
            nonce_digest: Sha256::digest(nonce).into(),
        })
    }
    fn bytes(&self) -> Vec<u8> {
        let mut b = prefix(
            b"ferroc:fleet:history-result-acceptance",
            HISTORY_QUERY_ACCEPTANCE_VERSION,
        );
        b.extend_from_slice(&self.offer_digest);
        b.extend_from_slice(&self.challenge_digest);
        b.extend_from_slice(&self.result_digest);
        b.extend_from_slice(&self.nonce_digest);
        b
    }
}
/// Closed identity signing domains. Confirm/Result use independent AEAD.
pub(super) enum SigningMessage<'a> {
    Offer(&'a HistoryOffer),
    Challenge(&'a HistoryOffer, &'a HistoryChallenge),
    ResultAccepted(&'a ResultAcceptance),
}
impl SigningMessage<'_> {
    pub(super) fn identity_and_bytes(&self) -> Result<([u8; 32], Vec<u8>)> {
        match self {
            Self::Offer(o) => Ok((o.source_identity, o.bytes()?)),
            Self::Challenge(o, c) => Ok((o.target_identity, c.bytes(o)?)),
            Self::ResultAccepted(a) => Ok((a.source_identity, a.bytes())),
        }
    }
}
fn verify(key: &[u8; 32], bytes: &[u8], signature: &[u8]) -> Result<()> {
    ensure!(signature.len() == 64, "invalid history signature length");
    UnparsedPublicKey::new(&ED25519, key)
        .verify(bytes, signature)
        .map_err(|_| anyhow::anyhow!("history signature invalid"))
}
struct QuerySecret(Zeroizing<[u8; 32]>);
impl QuerySecret {
    fn generate() -> Self {
        let mut b = Zeroizing::new([0; 32]);
        OsRng.fill_bytes(b.as_mut());
        Self(b)
    }
    fn public(&self) -> [u8; 32] {
        *PublicKey::from(&StaticSecret::from(*self.0)).as_bytes()
    }
    fn keys(&self, peer: [u8; 32], o: &HistoryOffer, c: &HistoryChallenge) -> Result<QueryKeys> {
        let x = StaticSecret::from(*self.0).diffie_hellman(&PublicKey::from(peer));
        ensure!(
            x.as_bytes().ct_eq(&[0; 32]).unwrap_u8() == 0,
            "noncontributory history ephemeral"
        );
        let shared = Zeroizing::new(x.to_bytes());
        let od = o.digest()?;
        let cd = c.digest(o)?;
        let derive = |kind: u8| -> Result<Zeroizing<[u8; 32]>> {
            let (mut info, salt) = if o.version == HISTORY_QUERY_VERSION {
                (
                    b"ferroc:fleet:history-query-key:v1\0".to_vec(),
                    b"ferroc:fleet:history-query-salt:v1".to_vec(),
                )
            } else {
                (
                    prefix(b"ferroc:fleet:history-query-key", o.version),
                    prefix(b"ferroc:fleet:history-query-salt", o.version),
                )
            };
            info.push(kind);
            info.extend_from_slice(&od);
            info.extend_from_slice(&cd);
            let mut out = Zeroizing::new([0; 32]);
            Hkdf::<Sha256>::new(Some(&salt), shared.as_ref())
                .expand(&info, out.as_mut())
                .map_err(|_| anyhow::anyhow!("history key derivation failed"))?;
            Ok(out)
        };
        Ok(QueryKeys {
            confirm: derive(1)?,
            result: derive(2)?,
        })
    }
}
struct QueryKeys {
    confirm: Zeroizing<[u8; 32]>,
    result: Zeroizing<[u8; 32]>,
}
fn aad(kind: u8, o: &HistoryOffer, c: &HistoryChallenge) -> Result<Vec<u8>> {
    let domain = match kind {
        1 if o.version == HISTORY_QUERY_VERSION => b"ferroc:fleet:history-confirm".as_slice(),
        2 if o.version == HISTORY_QUERY_VERSION => b"ferroc:fleet:history-result".as_slice(),
        1 if o.version == HISTORY_QUERY_ACCEPTANCE_VERSION => {
            b"ferroc:fleet:history-confirm".as_slice()
        }
        2 if o.version == HISTORY_QUERY_ACCEPTANCE_VERSION => {
            b"ferroc:fleet:history-result".as_slice()
        }
        _ => anyhow::bail!("unknown closed history AEAD domain"),
    };
    let mut b = prefix(domain, o.version);
    b.extend_from_slice(&o.digest()?);
    b.extend_from_slice(&c.digest(o)?);
    Ok(b)
}
fn seal(key: &[u8; 32], aad: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        plain.len() + 16 <= MAX_CIPHER,
        "history plaintext too large"
    );
    let mut b = Zeroizing::new(plain.to_vec());
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|_| anyhow::anyhow!("history key invalid"))?;
    let tag = cipher
        .encrypt_in_place_detached(Nonce::from_slice(&[0; 12]), aad, b.as_mut())
        .map_err(|_| anyhow::anyhow!("history encrypt failed"))?;
    let mut out = b.to_vec();
    out.extend_from_slice(&tag);
    Ok(out)
}
fn open(key: &[u8; 32], aad: &[u8], raw: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(
        (16..=MAX_CIPHER).contains(&raw.len()),
        "history ciphertext size invalid"
    );
    let (bytes, tag) = raw.split_at(raw.len() - 16);
    let mut b = Zeroizing::new(bytes.to_vec());
    Aes256Gcm::new_from_slice(key)
        .map_err(|_| anyhow::anyhow!("history key invalid"))?
        .decrypt_in_place_detached(
            Nonce::from_slice(&[0; 12]),
            aad,
            b.as_mut(),
            Tag::from_slice(tag),
        )
        .map_err(|_| anyhow::anyhow!("history ciphertext invalid"))?;
    Ok(b)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryQueryUnresolved {
    ResolverUnavailable,
    Unavailable,
    Cancelled,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "outcome",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
enum ResultBody {
    Unresolved(HistoryQueryUnresolved),
    TargetHistory(LocalTargetHistory),
}
impl ResultBody {
    fn validate(&self, j: &JobSpec) -> Result<()> {
        if let Self::TargetHistory(h) = self {
            ensure!(
                h.job_key() == &JobKey::from_job(j)
                    && h.job_digest() == j.digest()?
                    && h.target_settled_locally() == h.receipt().is_some()
                    && h.remote_ack_delivery() == RemoteAckDelivery::Unknown,
                "history result context/semantics invalid"
            );
            if let Some(r) = h.receipt() {
                ensure!(
                    !r.receipt_id.is_nil() && r.size == j.bytes_total && r.sha256 == j.sha256,
                    "history receipt differs from approved job"
                )
            }
        }
        Ok(())
    }
}
/// A descriptive report authenticated during THIS query, not a DATA completion,
/// current file observation, live task, ACK delivery proof or restorable owner.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryQueryObservation {
    observation_scope: &'static str,
    request_id: Uuid,
    source_scope: Uuid,
    target_scope: Uuid,
    job_key: JobKey,
    job_digest: [u8; 32],
    result_digest: [u8; 32],
    result: ResultBody,
    remote_ack_delivery: RemoteAckDelivery,
}
impl HistoryQueryObservation {
    pub(crate) fn request_id(&self) -> Uuid {
        self.request_id
    }
    pub fn target_history(&self) -> Option<&LocalTargetHistory> {
        match &self.result {
            ResultBody::TargetHistory(h) => Some(h),
            _ => None,
        }
    }
    pub fn unresolved(&self) -> Option<HistoryQueryUnresolved> {
        match self.result {
            ResultBody::Unresolved(r) => Some(r),
            _ => None,
        }
    }
    pub fn remote_ack_delivery(&self) -> RemoteAckDelivery {
        self.remote_ack_delivery
    }

    pub(crate) fn persist_remote_report(
        &self,
        journal: &SourceTaskJournal,
        request_id: Uuid,
    ) -> Result<()> {
        let target_history = self
            .target_history()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("history result has no target history"))?;
        ensure!(
            self.remote_ack_delivery == RemoteAckDelivery::Unknown,
            "history result has an unsupported ACK state"
        );
        let report = SourceRemoteHistoryReport {
            version: 1,
            request_id,
            wire_request_id: self.request_id,
            source_scope: self.source_scope,
            target_scope: self.target_scope,
            transfer_id: self.job_key.transfer_id(),
            file_id: self.job_key.file_id(),
            job_key: self.job_key.clone(),
            job_digest: self.job_digest,
            target_history,
            result_digest: self.result_digest,
            revision: 1,
        };
        journal.record_remote_history_report(&report)?;
        Ok(())
    }
}
