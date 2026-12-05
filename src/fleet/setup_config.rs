//! Local provisioning for the configured setup backend. Strict, local-only:
//! no token, no remote grant, no clock/trust import. Loading validates every
//! round BEFORE the agent opens a relay connection.
use super::{
    identity::{EndpointSlot, Fingerprint, IdentityStore, Protection},
    job::{FileGrant, JobSpec, LeaseProfile, Permission, ValidatedGrant},
    protocol::{Binding, MAX_DATA, device_digest},
    setup::PreparedSetup,
    setup_agent::{ConfiguredSetupPeer, LocalSetupApproval},
    setup_lease::{ApprovedLocalClock, SetupLease},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
#[cfg(test)]
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;
use zeroize::Zeroizing;
const MAX_CONFIG: u64 = 64 * 1024;
#[cfg(test)]
#[path = "setup_config_tests.rs"]
mod tests;
const MAX_ROUNDS: usize = 4;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    version: u16,
    identity_store: PathBuf,
    fleet: Uuid,
    device: String,
    protection: ProtectionFile,
    peer: PeerFile,
    rounds: Vec<RoundFile>,
    lease_authority: Option<LeaseAuthorityFile>,
    #[serde(default)]
    data_routes: bool,
    #[serde(default)]
    transfer: Option<TransferFile>,
    #[serde(default)]
    history: Option<HistoryFile>,
    #[cfg(feature = "fleet-quic")]
    candidate_exchange: Option<CandidateExchangeFile>,
}

#[cfg(feature = "fleet-quic")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CandidateExchangeFile {
    server: std::net::SocketAddr,
    observed_local: Option<std::net::SocketAddr>,
    local_bind: Option<std::net::SocketAddr>,
    observed_peer: std::net::SocketAddr,
    issued_at_ms: u64,
    expires_at_ms: u64,
    direct_quic: Option<DirectQuicFile>,
    #[serde(default)]
    allow_relay_fallback: bool,
}

#[cfg(feature = "fleet-quic")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DirectQuicFile {
    local_cert_der: PathBuf,
    local_key_pkcs8_der: PathBuf,
    peer_ca_der: PathBuf,
    peer_leaf_sha256: String,
    server_name: String,
    #[serde(default)]
    carrier_initiator: CarrierInitiatorFile,
}

#[cfg(feature = "fleet-quic")]
#[derive(Clone, Copy, Default, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum CarrierInitiatorFile {
    #[default]
    FileRole,
    PeerRole,
}

#[cfg(feature = "fleet-quic")]
pub(crate) struct DirectQuicConfig {
    trust: super::quic_probe::ProbeTrust,
    pub(crate) server_name: String,
    pub(crate) carrier_initiator: CarrierInitiator,
}

#[cfg(feature = "fleet-quic")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CarrierInitiator {
    #[default]
    FileRole,
    PeerRole,
}

#[cfg(feature = "fleet-quic")]
impl DirectQuicConfig {
    fn load(file: DirectQuicFile) -> Result<Self> {
        use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName};
        use std::io::Read;
        ensure!(
            file.server_name.len() <= 253
                && ServerName::try_from(file.server_name.as_str()).is_ok(),
            "invalid direct QUIC server name"
        );
        let pin = Fingerprint::parse_hex(&file.peer_leaf_sha256)?;
        for path in [
            &file.local_cert_der,
            &file.local_key_pkcs8_der,
            &file.peer_ca_der,
        ] {
            super::fence::local_path(path)?;
        }
        let cert = CertificateDer::from(read_bounded(&file.local_cert_der)?);
        let mut roots = rustls::RootCertStore::empty();
        roots.add(CertificateDer::from(read_bounded(&file.peer_ca_der)?))?;
        let mut key = Zeroizing::new(Vec::new());
        super::identity::open_private(&file.local_key_pkcs8_der, false)?
            .take(MAX_CONFIG + 1)
            .read_to_end(&mut key)?;
        ensure!(
            !key.is_empty() && key.len() as u64 <= MAX_CONFIG,
            "invalid direct QUIC private key size"
        );
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            std::mem::take(&mut *key),
        ));
        let provider = rustls::crypto::ring::default_provider();
        let signing_key = provider
            .key_provider
            .load_private_key(key.clone_key())
            .context("invalid direct QUIC PKCS#8 key")?;
        let local_chain = vec![cert];
        rustls::sign::CertifiedKey::new(local_chain.clone(), signing_key)
            .keys_match()
            .context("direct QUIC certificate/key mismatch")?;
        let peer_leaf_sha256 = pin.bytes();
        Ok(Self {
            trust: super::quic_probe::ProbeTrust {
                local_chain,
                local_key: key,
                peer_roots: roots,
                peer_leaf_sha256,
            },
            server_name: file.server_name,
            carrier_initiator: match file.carrier_initiator {
                CarrierInitiatorFile::FileRole => CarrierInitiator::FileRole,
                CarrierInitiatorFile::PeerRole => CarrierInitiator::PeerRole,
            },
        })
    }

    pub(crate) fn trust(&self) -> super::quic_probe::ProbeTrust {
        super::quic_probe::ProbeTrust {
            local_chain: self.trust.local_chain.clone(),
            local_key: self.trust.local_key.clone_key(),
            peer_roots: self.trust.peer_roots.clone(),
            peer_leaf_sha256: self.trust.peer_leaf_sha256,
        }
    }
}

#[cfg(feature = "fleet-quic")]
pub(crate) enum CandidateLocalObservation {
    Configured(std::net::SocketAddr),
    Stun(std::net::SocketAddr),
}

#[cfg(feature = "fleet-quic")]
pub(crate) struct CandidateExchangeConfig {
    pub(crate) round: Uuid,
    pub(crate) peer: String,
    pub(crate) claim: super::candidate::DirectClaim,
    pub(crate) local: CandidateLocalObservation,
    pub(crate) direct: Option<DirectQuicConfig>,
    pub(crate) allow_relay_fallback: bool,
    // Consumed by the feature-gated stock candidate session; no default path uses it.
    #[allow(dead_code)]
    pub(crate) carrier_initiator: CarrierInitiator,
}
/// Explicit history selection for one provisioned round and one local history
/// object. A bounded retry plan is a separate local opt-in.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoryFile {
    #[serde(default)]
    mcp: bool,
    round_id: Uuid,
    request_id: Uuid,
    #[serde(default)]
    consumption_proof: bool,
    source_task_db: Option<PathBuf>,
    target_db: Option<PathBuf>,
    retry: Option<HistoryRetryPlan>,
}
/// Explicit local successor IDs and a fixed admission/connection budget.
/// Each attempt still creates a new Runtime and current local query approval.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryRetryPlan {
    request_ids: Vec<Uuid>,
    budget_ms: u64,
}
impl HistoryRetryPlan {
    fn validate(&self, first: Uuid, consumption_proof: bool) -> Result<()> {
        ensure!(
            consumption_proof,
            "history retry requires explicit v2 result acceptance"
        );
        ensure!(
            (2..=3).contains(&self.request_ids.len()),
            "history retry needs two or three explicit attempts"
        );
        ensure!(
            (1..=90_000).contains(&self.budget_ms),
            "history retry budget must be within 90 seconds"
        );
        ensure!(
            self.request_ids[0] == first,
            "history retry must start with the configured request id"
        );
        for (index, id) in self.request_ids.iter().enumerate() {
            ensure!(
                !id.is_nil() && !self.request_ids[..index].contains(id),
                "history retry requires fresh non-nil request IDs"
            );
        }
        Ok(())
    }
    pub fn request_ids(&self) -> &[Uuid] {
        &self.request_ids
    }
    pub fn budget(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.budget_ms)
    }
}
#[derive(Clone)]
struct HistoryConfig {
    mcp: bool,
    round_id: Uuid,
    request_id: Uuid,
    consumption_proof: bool,
    source_task_db: Option<PathBuf>,
    target_db: Option<PathBuf>,
    retry: Option<HistoryRetryPlan>,
}
/// Explicit LOCAL opt-in to drive the existing source/target pumps for the
/// provisioned rounds. Paths and grants still come from the approved rounds.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TransferFile {
    window_chunks: u8,
    /// Local opt-in; never read from relay/peer messages.
    #[serde(default)]
    cooperative_cancel: bool,
    retained_checkpoint_bytes: Option<u64>,
    /// Explicit local acceptance of Linux anonymous-byte loss on last-FD drop.
    #[serde(default)]
    linux_anonymous_stage: bool,
    host_db: Option<PathBuf>,
    /// Existing private DB for source-side task history. It is never the target host DB.
    source_task_db: Option<PathBuf>,
    create_parents_below: Option<PathBuf>,
    #[serde(default)]
    mcp: bool,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum LeaseAuthorityFile {
    SingleOwnerSystemClock {
        #[serde(rename = "uncertaintyMs")]
        uncertainty_ms: u64,
    },
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum ProtectionFile {
    WindowsCurrentUser,
    SuppliedKeyEnv { name: String },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PeerFile {
    device: String,
    fingerprint: String,
    slot: SlotFile,
    profile: ProfileFile,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum SlotFile {
    Primary,
    Fallback,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum ProfileFile {
    Rotating,
    SingleOwner,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RoundFile {
    pub(crate) id: Uuid,
    pub(crate) role: RoleFile,
    job: JobSpec,
    source_session: Uuid,
    target_session: Uuid,
    chunk_bytes: u32,
    lease_ms: u64,
    issued_at_ms: u64,
    authorization_id: Uuid,
    key_epoch: Uuid,
    pub(super) recovery: Option<RecoveryPlan>,
}
/// LOCAL descriptive selection only. This deserialized object cannot construct
/// a lease, StoppedCreators or a writer. Target admission checks actual same-DB
/// row/object/checkpoint again, and recovery admission still requires BOTH fresh proofs.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RecoveryPlan {
    pub(crate) old_job: JobSpec,
    pub(crate) checkpoint: super::journal::PrefixCheckpoint,
    pub(crate) stopped_owner: Option<Uuid>,
    pub(crate) revision: Option<u64>,
    pub(crate) max_prefix_bytes: u64,
    /// Explicit local recovery mode; the two job digests bind the deadline.
    #[serde(default)]
    pub(crate) retain_job_deadline: bool,
    /// Local source-history lineage only; never part of resume canonical bytes.
    #[serde(default)]
    pub(crate) lineage_id: Option<Uuid>,
    /// Monotonic local recovery generation, starting at one.
    #[serde(default = "default_recovery_generation")]
    pub(crate) generation: u64,
}
fn default_recovery_generation() -> u64 {
    1
}
impl RecoveryPlan {
    pub(crate) fn condition(
        &self,
        next: &ValidatedGrant,
    ) -> Result<super::resume_condition::ResumeProposal> {
        let operation = self.bound_operation(next)?;
        ensure!(
            !operation || (self.retain_job_deadline && self.lineage_id.is_some()),
            "bound recovery operation requires an explicit lineage and retained job deadline"
        );
        ensure!(
            !self.retain_job_deadline || next.job().deadline_ms == self.old_job.deadline_ms,
            "bounded recovery must retain the original job deadline"
        );
        super::resume_condition::ResumeProposal::build(&self.old_job, &self.checkpoint, next)
    }

    pub(crate) fn bound_operation(&self, next: &ValidatedGrant) -> Result<bool> {
        super::recovery_proposal::validate_operation_keys(
            &self.old_job.idempotency_key,
            &next.job().idempotency_key,
            self.local_lineage_id(),
            self.generation,
        )
    }

    pub(crate) fn local_lineage_id(&self) -> Uuid {
        self.lineage_id.unwrap_or(self.old_job.transfer_id)
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn source_history_input(
        &self,
        next: &ValidatedGrant,
    ) -> Result<super::source_task_journal::SourceRecoveryInput> {
        self.validate(RoleFile::Source, next)?;
        let condition = self.condition(next)?;
        let job = next.job();
        Ok(super::source_task_journal::SourceRecoveryInput {
            lineage_id: self.local_lineage_id(),
            generation: self.generation,
            old_job_digest: self.old_job.digest()?,
            old_transfer_id: self.old_job.transfer_id,
            old_file_id: self.old_job.file_id,
            old_idempotency_key: self.old_job.idempotency_key.clone(),
            new_job_digest: job.digest()?,
            new_transfer_id: job.transfer_id,
            new_file_id: job.file_id,
            new_idempotency_key: job.idempotency_key.clone(),
            checkpoint_bytes: condition.prefix_bytes(),
            checkpoint_sha256: condition.prefix_sha256(),
            condition_digest: condition.digest(),
        })
    }
    fn validate(&self, role: RoleFile, next: &ValidatedGrant) -> Result<()> {
        self.condition(next)?;
        ensure!(self.generation > 0, "recovery generation must be positive");
        ensure!(
            self.generation <= i64::MAX as u64,
            "recovery generation exceeds journal range"
        );
        ensure!(
            !self.lineage_id.is_some_and(|id| id.is_nil()),
            "recovery lineage id must be non-nil"
        );
        ensure!(
            self.generation == 1 || self.lineage_id.is_some(),
            "repeated recovery requires an explicit lineage id"
        );
        ensure!(
            self.max_prefix_bytes <= 1u64 << 30 && self.checkpoint.bytes() <= self.max_prefix_bytes,
            "recovery prefix exceeds local budget"
        );
        match role {
            RoleFile::Target => ensure!(
                self.stopped_owner.is_some_and(|o| !o.is_nil())
                    && self.revision.is_some_and(|r| r > 0),
                "target recovery needs explicit stopped owner and row revision"
            ),
            RoleFile::Source => ensure!(
                self.stopped_owner.is_none() && self.revision.is_none(),
                "source cannot select a target DB owner/revision"
            ),
        }
        Ok(())
    }
}
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RoleFile {
    Source,
    Target,
}
/// Local query metadata only. It carries no setup grant, clock authority,
/// lease, route ticket or pre-approved query owner. The query scope must still
/// authorize the exact original job against current trust and local history.
pub struct LocalHistoryQueryDescriptor {
    pub identity: Arc<IdentityStore>,
    pub peer: ConfiguredSetupPeer,
    pub job: JobSpec,
}
pub type HistoryRound = (Uuid, RoleFile, Uuid, PathBuf, LocalHistoryQueryDescriptor);
impl RoundFile {
    /// Descriptive resume digest from the relay operator's OWN local round file.
    pub(crate) fn recovery_condition(
        &self,
        next: &ValidatedGrant,
    ) -> Result<Option<super::resume_condition::ResumeProposal>> {
        self.recovery
            .as_ref()
            .map(|r| {
                r.validate(self.role, next)?;
                r.condition(next)
            })
            .transpose()
    }
    /// Same canonical builder for LOCAL agent and relay configuration only.
    pub(crate) fn materialize(&self, profile: LeaseProfile) -> Result<ValidatedGrant> {
        ensure!(
            self.job.route.relay_permitted()
                && (1..=MAX_DATA).contains(&(self.chunk_bytes as usize)),
            "invalid local round route/chunk"
        );
        self.build_grant(profile)
    }

    fn build_grant(&self, profile: LeaseProfile) -> Result<ValidatedGrant> {
        let binding = Binding {
            fleet_id: self.job.fleet_id,
            source_device: self.job.source_device,
            target_device: self.job.target_device,
            source_session: self.source_session,
            target_session: self.target_session,
            transfer_id: self.job.transfer_id,
            file_id: self.job.file_id,
            authorization_id: self.authorization_id,
            key_epoch: self.key_epoch,
        };
        FileGrant {
            binding,
            job_digest: self.job.digest()?,
            permission: if self.job.overwrite {
                Permission::ReplaceExistingFile
            } else {
                Permission::SendFileNoClobber
            },
            chunk_bytes: self.chunk_bytes,
            issued_at_ms: self.issued_at_ms,
            expires_at_ms: self
                .issued_at_ms
                .checked_add(self.lease_ms)
                .context("setup lease overflow")?,
        }
        .validate_for_profile(self.job.clone(), profile)
    }
}
pub struct ProvisionedRound {
    pub id: Uuid,
    pub role: RoleFile,
    pub(crate) proposal: ValidatedGrant,
    pub(crate) recovery: Option<RecoveryPlan>,
    pub(crate) clock: Option<Arc<ApprovedLocalClock>>,
    pub(crate) dynamic: bool,
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) directory: Option<Arc<super::directory_apply::DirectoryRoundBinding>>,
}
/// Loaded configuration. Holds the DECRYPTED identity store, so it is not
/// Clone/Debug/Serialize and must stay inside the trusted process.
pub struct SetupProvision {
    store: Arc<IdentityStore>,
    peer: ConfiguredSetupPeer,
    rounds: Arc<super::local_rounds::LocalRoundRegistry>,
    lease_clock: Option<Arc<ApprovedLocalClock>>,
    data_routes: bool,
    transfer: Option<Arc<TransferPlan>>,
    history: Option<HistoryConfig>,
    #[cfg(feature = "fleet-quic")]
    candidate_exchange: Option<CandidateExchangeConfig>,
}
pub(crate) struct TransferPlan {
    window_chunks: u8,
    cooperative_cancel: bool,
    retained_checkpoint_bytes: Option<u64>,
    linux_anonymous_stage: bool,
    #[cfg(any(windows, target_os = "linux"))]
    host_db: Option<PathBuf>,
    #[cfg(any(windows, target_os = "linux"))]
    source_task_db: Option<PathBuf>,
    create_parents_below: Option<PathBuf>,
    mcp: bool,
}
impl TransferPlan {
    pub(crate) fn cooperative_cancel(&self) -> bool {
        self.cooperative_cancel
    }
    pub(crate) fn retained_checkpoint_bytes(&self) -> Option<u64> {
        self.retained_checkpoint_bytes
    }
    pub(crate) fn window_chunks(&self) -> u8 {
        self.window_chunks
    }
    pub(crate) fn linux_anonymous_stage(&self) -> bool {
        self.linux_anonymous_stage
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn host_db(&self) -> Option<&Path> {
        self.host_db.as_deref()
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn source_task_db(&self) -> Option<&Path> {
        self.source_task_db.as_deref()
    }
    pub(crate) fn create_parents_below(&self) -> Option<&Path> {
        self.create_parents_below.as_deref()
    }
    pub(crate) fn mcp(&self) -> bool {
        self.mcp
    }
}
pub(crate) fn read_bounded(path: &Path) -> Result<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path).context("setup config missing")?;
    ensure!(meta.is_file(), "setup config must be a regular file");
    ensure!(meta.len() <= MAX_CONFIG, "setup config too large");
    #[cfg(windows)]
    ensure!(
        meta.file_attributes() & 0x400 == 0,
        "setup config must not be a reparse point"
    );
    use std::io::Read;
    let mut raw = Vec::new();
    std::fs::File::open(path)
        .context("setup config unreadable")?
        .take(MAX_CONFIG + 1)
        .read_to_end(&mut raw)?;
    ensure!(
        raw.len() as u64 <= MAX_CONFIG,
        "setup config grew beyond limit"
    );
    Ok(raw)
}
fn protection(file: ProtectionFile) -> Result<Protection> {
    match file {
        ProtectionFile::WindowsCurrentUser => {
            #[cfg(windows)]
            {
                Protection::windows_current_user()
            }
            #[cfg(not(windows))]
            {
                anyhow::bail!("windowsCurrentUser protection requires Windows")
            }
        }
        ProtectionFile::SuppliedKeyEnv { name } => {
            ensure!(
                !name.is_empty()
                    && name.len() <= 128
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'),
                "invalid wrapping key environment name"
            );
            let value = Zeroizing::new(
                std::env::var(&name)
                    .with_context(|| format!("wrapping key environment {name} is not set"))?,
            );
            // Same 64-hex encoding as the fleet CLI; the value is never echoed.
            ensure!(
                value.len() == 64 && value.is_ascii(),
                "wrapping key must be exactly 64 hexadecimal characters"
            );
            let mut key = Zeroizing::new([0u8; 32]);
            for (i, byte) in key.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16)
                    .map_err(|_| anyhow::anyhow!("invalid wrapping key hex"))?;
            }
            Protection::supplied_key(key)
        }
    }
}
impl SetupProvision {
    pub fn load(path: &Path, expected_device: &str) -> Result<Self> {
        Self::load_local(path, expected_device, None)
    }

    /// Explicit target-only CLI provisioning. No static rounds are admitted.
    #[cfg(any(windows, target_os = "linux"))]
    pub fn load_directory_target(path: &Path, expected_device: &str) -> Result<Self> {
        Self::load_local(path, expected_device, Some(RoleFile::Target))
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub fn load_directory_source(path: &Path, expected_device: &str) -> Result<Self> {
        Self::load_local(path, expected_device, Some(RoleFile::Source))
    }

    fn load_local(path: &Path, expected_device: &str, directory: Option<RoleFile>) -> Result<Self> {
        let directory_target = directory == Some(RoleFile::Target);
        let raw = read_bounded(path)?;
        let file: File = serde_json::from_slice(&raw).context("invalid setup config")?;
        ensure!(file.version == 2, "unsupported setup config version");
        ensure!(
            file.device == expected_device,
            "setup config device differs from this agent"
        );
        if let Some(role) = directory {
            ensure!(
                file.rounds.is_empty(),
                "directory {} setup must have no static rounds",
                if role == RoleFile::Target {
                    "target"
                } else {
                    "source"
                }
            );
            ensure!(
                file.history.is_none() && file.data_routes && file.lease_authority.is_some(),
                "directory target requires DATA-only setup provision"
            );
            let plan = file
                .transfer
                .as_ref()
                .context("directory target transfer provision missing")?;
            ensure!(
                plan.create_parents_below.is_none()
                    && plan.retained_checkpoint_bytes.is_none()
                    && plan.source_task_db.is_none()
                    && match role {
                        RoleFile::Target => !plan.mcp && plan.host_db.is_some(),
                        RoleFile::Source =>
                            plan.mcp
                                && plan.host_db.is_none()
                                && !plan.linux_anonymous_stage
                                && !plan.cooperative_cancel,
                    },
                "invalid directory transfer provision"
            );
        } else {
            ensure!(
                (1..=MAX_ROUNDS).contains(&file.rounds.len()),
                "setup config needs 1..=4 rounds"
            );
        }
        ensure!(
            file.history.is_none() || (!file.data_routes && file.transfer.is_none()),
            "history-only configuration cannot enable DATA routes or transfer"
        );
        ensure!(
            file.history.is_none() || file.lease_authority.is_none(),
            "history-only configuration cannot import DATA lease authority"
        );
        let store = Arc::new(IdentityStore::open(
            &file.identity_store,
            protection(file.protection)?,
            file.fleet,
            &file.device,
        )?);
        let fingerprint = Fingerprint::parse_hex(&file.peer.fingerprint)?;
        let peer = store
            .peers()?
            .into_iter()
            .find(|p| p.device() == file.peer.device)
            .context("setup peer is not enrolled")?;
        ensure!(
            peer.fingerprint(file.fleet)? == fingerprint,
            "setup peer fingerprint differs from the enrolled key"
        );
        let slot = match file.peer.slot {
            SlotFile::Primary => EndpointSlot::Primary,
            SlotFile::Fallback => EndpointSlot::Fallback,
        };
        ensure!(
            store
                .endpoints_for(&file.peer.device)?
                .iter()
                .any(|e| e.slot() == slot),
            "configured setup endpoint slot is missing"
        );
        let profile = match file.peer.profile {
            ProfileFile::Rotating => LeaseProfile::Rotating,
            ProfileFile::SingleOwner => LeaseProfile::SingleOwner,
        };
        let lease_clock = match file.lease_authority {
            None => None,
            Some(LeaseAuthorityFile::SingleOwnerSystemClock { uncertainty_ms }) => {
                ensure!(
                    profile == LeaseProfile::SingleOwner,
                    "local clock approval requires single-owner profile"
                );
                Some(Arc::new(ApprovedLocalClock::single_owner_system_clock(
                    uncertainty_ms,
                )?))
            }
        };
        ensure!(
            !file.data_routes || lease_clock.is_some(),
            "DATA routes require explicit local lease authority"
        );
        #[cfg(feature = "fleet-quic")]
        let candidate_exchange = if let Some(c) = file.candidate_exchange {
            use super::{candidate::DirectClaim, job::RoutePolicy};
            ensure!(
                directory.is_none()
                    && file.rounds.len() == 1
                    && file.history.is_none()
                    && lease_clock.is_some()
                    && file.transfer.as_ref().is_none_or(|t| !t.mcp),
                "candidate exchange requires one static non-MCP DATA round"
            );
            let round = &file.rounds[0];
            let direct = c.direct_quic.is_some();
            ensure!(
                !c.allow_relay_fallback || direct,
                "allowRelayFallback requires directQuic"
            );
            ensure!(
                round.recovery.is_none(),
                "candidate exchange requires a fresh round"
            );
            if direct {
                ensure!(
                    cfg!(any(windows, target_os = "linux")),
                    "stock direct QUIC is unsupported on this platform"
                );
                if c.allow_relay_fallback {
                    ensure!(
                        file.data_routes
                            && round.job.route == RoutePolicy::DirectPreferred
                            && c.local_bind.is_some(),
                        "allowRelayFallback requires DirectPreferred, localBind, and DATA routes on"
                    );
                } else {
                    ensure!(
                        !file.data_routes
                            && round.job.route == RoutePolicy::DirectOnly
                            && c.local_bind.is_some(),
                        "directQuic requires DirectOnly, localBind, and DATA routes off"
                    );
                }
                let t = file
                    .transfer
                    .as_ref()
                    .context("directQuic requires a local transfer plan")?;
                ensure!(
                    !t.cooperative_cancel
                        && t.retained_checkpoint_bytes.is_none()
                        && t.create_parents_below.is_none(),
                    "directQuic supports only ordinary fresh transfers with existing parents"
                );
            } else {
                ensure!(
                    file.data_routes,
                    "candidate exchange requires one static non-MCP DATA round"
                );
                ensure!(
                    round.job.route == RoutePolicy::DirectPreferred,
                    "candidate exchange requires a fresh DirectPreferred round"
                );
            }
            let lease_end = round
                .issued_at_ms
                .checked_add(round.lease_ms)
                .context("setup lease limits overflow")?;
            ensure!(
                c.issued_at_ms >= round.issued_at_ms
                    && c.expires_at_ms <= lease_end
                    && c.expires_at_ms <= round.job.deadline_ms,
                "candidate window is outside the configured grant"
            );
            let carrier_initiator = c
                .direct_quic
                .as_ref()
                .map(|d| match d.carrier_initiator {
                    CarrierInitiatorFile::FileRole => CarrierInitiator::FileRole,
                    CarrierInitiatorFile::PeerRole => CarrierInitiator::PeerRole,
                })
                .unwrap_or_default();
            let claim =
                DirectClaim::new(c.server, c.observed_peer, c.issued_at_ms, c.expires_at_ms)?;
            claim.live_window()?;
            let local = match (c.observed_local, c.local_bind) {
                (Some(observed), None) => {
                    DirectClaim::new(c.server, observed, c.issued_at_ms, c.expires_at_ms)?
                        .live_window()?;
                    CandidateLocalObservation::Configured(observed)
                }
                (None, Some(bind)) => {
                    ensure!(
                        bind.is_ipv4() && super::route_strategy::unicast(bind.ip()),
                        "candidate localBind must be a concrete IPv4 address"
                    );
                    CandidateLocalObservation::Stun(bind)
                }
                _ => anyhow::bail!(
                    "candidate exchange needs exactly one of observedLocal and localBind"
                ),
            };
            Some(CandidateExchangeConfig {
                round: round.id,
                peer: file.peer.device.clone(),
                claim,
                local,
                direct: c.direct_quic.map(DirectQuicConfig::load).transpose()?,
                allow_relay_fallback: c.allow_relay_fallback,
                carrier_initiator,
            })
        } else {
            None
        };
        let history = match file.history {
            None => None,
            Some(history) => {
                ensure!(
                    !history.request_id.is_nil(),
                    "history request id must be non-nil"
                );
                let round = file
                    .rounds
                    .iter()
                    .find(|round| round.id == history.round_id)
                    .context("history round is not configured")?;
                ensure!(
                    history.source_task_db.is_some() ^ history.target_db.is_some(),
                    "history config needs exactly one local history database"
                );
                match round.role {
                    RoleFile::Source => ensure!(
                        history.source_task_db.is_some() && history.target_db.is_none(),
                        "source history config needs sourceTaskDb"
                    ),
                    RoleFile::Target => ensure!(
                        history.target_db.is_some() && history.source_task_db.is_none(),
                        "target history config needs targetDb"
                    ),
                }
                for database in [&history.source_task_db, &history.target_db]
                    .into_iter()
                    .flatten()
                {
                    ensure!(
                        database.is_absolute() && !database.as_os_str().is_empty(),
                        "history database must be an absolute local path"
                    );
                }
                if let Some(retry) = &history.retry {
                    retry.validate(history.request_id, history.consumption_proof)?;
                }
                ensure!(
                    !history.mcp
                        || (round.role == RoleFile::Source
                            && history.consumption_proof
                            && history.retry.is_some()),
                    "history MCP requires a source-only explicit bounded v2 retry plan"
                );
                Some(HistoryConfig {
                    mcp: history.mcp,
                    round_id: history.round_id,
                    request_id: history.request_id,
                    consumption_proof: history.consumption_proof,
                    source_task_db: history.source_task_db,
                    target_db: history.target_db,
                    retry: history.retry,
                })
            }
        };

        #[cfg(not(feature = "fleet-quic"))]
        let direct_quic = false;
        #[cfg(feature = "fleet-quic")]
        let direct_quic = candidate_exchange
            .as_ref()
            .is_some_and(|c| c.direct.is_some());
        let transfer = match file.transfer {
            None => None,
            Some(t) => {
                ensure!(
                    (file.data_routes || direct_quic) && lease_clock.is_some(),
                    "transfer requires DATA routes and local lease authority"
                );
                ensure!(
                    (1..=8).contains(&t.window_chunks),
                    "invalid transfer window"
                );
                if t.cooperative_cancel {
                    ensure!(
                        t.mcp || file.rounds.iter().all(|r| r.role != RoleFile::Source),
                        "cooperative source cancellation requires the local MCP task owner"
                    );
                }
                if let Some(db) = &t.host_db {
                    ensure!(
                        db.is_absolute() && !db.as_os_str().is_empty(),
                        "transfer host database must be an absolute local path"
                    );
                }
                #[cfg(not(any(windows, target_os = "linux")))]
                ensure!(
                    t.source_task_db.is_none(),
                    "source task database is unsupported on this platform"
                );
                if let Some(db) = &t.source_task_db {
                    ensure!(
                        db.is_absolute() && !db.as_os_str().is_empty(),
                        "source task database must be an absolute local path"
                    );
                    super::fence::local_path(db)?;
                    ensure!(
                        t.host_db.as_ref() != Some(db),
                        "source task database must differ from target host database"
                    );
                }
                ensure!(
                    t.host_db.is_some() || !file.rounds.iter().any(|r| r.role == RoleFile::Target),
                    "target rounds require a local host database"
                );
                let has_source_recovery = file
                    .rounds
                    .iter()
                    .any(|r| r.role == RoleFile::Source && r.recovery.is_some());
                ensure!(
                    t.source_task_db.is_none()
                        || ((t.mcp || has_source_recovery)
                            && file.rounds.iter().any(|r| r.role == RoleFile::Source)),
                    "source task database requires MCP or source recovery and a source round"
                );
                let has_target =
                    directory_target || file.rounds.iter().any(|r| r.role == RoleFile::Target);
                if let Some(interval) = t.retained_checkpoint_bytes {
                    ensure!(
                        has_target
                            && !t.linux_anonymous_stage
                            && (65536..=1u64 << 30).contains(&interval),
                        "retained checkpoints require a named target and bounded interval"
                    );
                    let has_recovery = file.rounds.iter().any(|r| r.recovery.is_some());
                    let has_recovery_target = file
                        .rounds
                        .iter()
                        .any(|r| r.role == RoleFile::Target && r.recovery.is_some());
                    let has_fresh_target = file
                        .rounds
                        .iter()
                        .any(|r| r.role == RoleFile::Target && r.recovery.is_none());
                    ensure!(
                        !has_recovery_target || !has_fresh_target,
                        "checkpoint interval cannot mix fresh and recovery target rounds"
                    );
                    ensure!(
                        !has_recovery || has_recovery_target,
                        "checkpoint interval requires a target recovery round"
                    );
                }
                #[cfg(not(target_os = "linux"))]
                ensure!(
                    !t.linux_anonymous_stage,
                    "linuxAnonymousStage is Linux-only"
                );
                // An anonymous Linux stage may now carry a REPLACEMENT round, but
                // only when the job itself binds the authorized pre-image; the
                // publish step re-hashes the live destination against it inside the
                // retained gate and links once under a reserved name before an
                // atomic rename.
                ensure!(
                    !t.linux_anonymous_stage
                        || (has_target
                            && !file.rounds.iter().any(|r| {
                                r.role == RoleFile::Target
                                    && r.job.overwrite
                                    && r.job.pre_image_sha256.is_none()
                            })),
                    "anonymous stage requires no-clobber rounds or a replacement with its pre-image"
                );
                #[cfg(target_os = "linux")]
                ensure!(
                    !has_target
                        || t.linux_anonymous_stage
                        || t.retained_checkpoint_bytes.is_some()
                        || (!directory_target
                            && file
                                .rounds
                                .iter()
                                .filter(|r| r.role == RoleFile::Target)
                                .all(|r| r.recovery.is_some())),
                    "Linux target requires explicit linuxAnonymousStage approval"
                );
                if let Some(root) = &t.create_parents_below {
                    ensure!(
                        file.rounds.iter().any(|r| r.role == RoleFile::Target),
                        "parent creation needs a local target round"
                    );
                    super::fence::local_path(root)?;
                    #[cfg(not(any(windows, target_os = "linux")))]
                    anyhow::bail!("target parent creation is unsupported on this platform");
                    #[cfg(any(windows, target_os = "linux"))]
                    super::identity::open_private(root, true)
                        .context("parent creation requires an existing private root")?;
                }
                Some(Arc::new(TransferPlan {
                    window_chunks: t.window_chunks,
                    cooperative_cancel: t.cooperative_cancel,
                    retained_checkpoint_bytes: t.retained_checkpoint_bytes,
                    linux_anonymous_stage: t.linux_anonymous_stage,
                    #[cfg(any(windows, target_os = "linux"))]
                    host_db: t.host_db,
                    #[cfg(any(windows, target_os = "linux"))]
                    source_task_db: t.source_task_db,
                    create_parents_below: t.create_parents_below,
                    mcp: t.mcp,
                }))
            }
        };
        let local = device_digest(&file.device)?;
        let mut seen = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        let mut bindings = std::collections::HashSet::new();
        let mut rounds = Vec::with_capacity(file.rounds.len());
        let configured_round_count = file.rounds.len();
        for round in file.rounds {
            ensure!(
                !round.id.is_nil() && ids.insert(round.id),
                "nil or duplicate setup round id"
            );
            ensure!(
                round.source_session != round.target_session,
                "setup sessions must differ"
            );
            ensure!(
                round.chunk_bytes > 0 && round.chunk_bytes as usize <= MAX_DATA,
                "invalid setup chunk size"
            );
            ensure!(
                round.job.route.relay_permitted() || direct_quic,
                "setup requires relay-only"
            );
            ensure!(round.job.fleet_id == file.fleet, "setup job fleet mismatch");
            let (mine, theirs) = match round.role {
                RoleFile::Source => (round.job.source_device, round.job.target_device),
                RoleFile::Target => (round.job.target_device, round.job.source_device),
            };
            ensure!(mine == local, "setup role differs from configured device");
            ensure!(
                theirs == device_digest(&file.peer.device)?,
                "setup peer differs from job peer"
            );
            ensure!(
                seen.insert(round.job.digest()?),
                "duplicate setup job digest"
            );

            ensure!(
                bindings.insert((round.authorization_id, round.key_epoch)),
                "duplicate setup binding"
            );
            if round.role == RoleFile::Target
                && let Some(root) = transfer.as_ref().and_then(|t| t.create_parents_below())
            {
                super::target_directories::validate_scope(
                    root,
                    Path::new(&round.job.destination_path),
                )?;
            }
            let proposal = if direct_quic {
                round.build_grant(profile)?
            } else {
                round.materialize(profile)?
            };
            if let Some(recovery) = &round.recovery {
                let plan = transfer
                    .as_ref()
                    .context("recovery requires explicit transfer configuration")?;
                ensure!(
                    plan.create_parents_below.is_none() && !plan.linux_anonymous_stage,
                    "recovery needs existing parents and a named stage"
                );
                if plan.mcp {
                    ensure!(
                        round.role == RoleFile::Source && configured_round_count == 1,
                        "MCP recovery requires exactly one source recovery round"
                    );
                    #[cfg(any(windows, target_os = "linux"))]
                    ensure!(
                        plan.source_task_db.is_some(),
                        "MCP recovery requires an explicit source task database"
                    );
                    #[cfg(not(any(windows, target_os = "linux")))]
                    anyhow::bail!("MCP recovery is unsupported on this platform");
                }
                recovery.validate(round.role, &proposal)?;
                if round.role == RoleFile::Source && recovery.bound_operation(&proposal)? {
                    #[cfg(any(windows, target_os = "linux"))]
                    ensure!(
                        plan.source_task_db.is_some(),
                        "bound recovery operation requires an explicit source task database"
                    );
                    #[cfg(not(any(windows, target_os = "linux")))]
                    anyhow::bail!(
                        "bound recovery operations are unsupported on this source platform"
                    );
                }
            }
            if let Some(clock) = &lease_clock {
                clock.validate_grant(&proposal)?;
            }
            rounds.push(ProvisionedRound {
                id: round.id,
                role: round.role,
                proposal,
                recovery: round.recovery,
                clock: lease_clock.clone(),
                dynamic: false,
                #[cfg(any(windows, target_os = "linux"))]
                directory: None,
            });
        }
        let peer = ConfiguredSetupPeer {
            device: file.peer.device,
            fingerprint,
            slot,
            profile,
        };
        let rounds = super::local_rounds::LocalRoundRegistry::new(
            store.clone(),
            peer.clone(),
            transfer.clone(),
            file.data_routes,
            rounds,
        )?;
        Ok(Self {
            store,
            peer,
            rounds,
            lease_clock,
            data_routes: file.data_routes,
            transfer,
            history,
            #[cfg(feature = "fleet-quic")]
            candidate_exchange,
        })
    }
    pub(crate) fn validate_route_origin(&self, relay: &str) -> Result<()> {
        let check = self.data_routes;
        #[cfg(feature = "fleet-quic")]
        let check = check
            || self
                .candidate_exchange
                .as_ref()
                .is_some_and(|c| c.direct.is_some());
        if !check {
            return Ok(());
        }
        let actual = crate::transport::relay_url(relay)?;
        ensure!(actual.path() == "/", "DATA relay must be origin URL");
        let endpoint = self
            .store
            .endpoints_for(&self.peer.device)?
            .into_iter()
            .find(|e| e.slot() == self.peer.slot)
            .context("DATA endpoint missing")?;
        ensure!(
            crate::transport::relay_url(endpoint.url())? == actual,
            "DATA relay differs from approved endpoint"
        );
        Ok(())
    }
    pub(crate) fn data_routes_requested(&self) -> bool {
        self.data_routes
    }
    #[cfg(feature = "fleet-quic")]
    pub(crate) fn candidate_exchange(&self) -> Option<&CandidateExchangeConfig> {
        self.candidate_exchange.as_ref()
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn validate_directory_source(
        &self,
        fleet: Uuid,
        device: &str,
        target: &str,
    ) -> Result<()> {
        ensure!(
            self.store.issuance_scope() == (fleet, device)
                && self.peer.device == target
                && self.peer.profile == LeaseProfile::SingleOwner,
            "directory source provision differs from confirmed identity/peer/profile"
        );
        self.validate_directory_source_tasks()
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn validate_directory_source_tasks(&self) -> Result<()> {
        let plan = self
            .transfer()
            .context("directory source transfer provision missing")?;
        ensure!(
            self.data_routes
                && self.lease_clock.is_some()
                && self.peer.profile == LeaseProfile::SingleOwner
                && self.history.is_none()
                && plan.mcp()
                && plan.host_db().is_none()
                && plan.source_task_db().is_none()
                && plan.create_parents_below().is_none()
                && plan.retained_checkpoint_bytes().is_none()
                && !plan.linux_anonymous_stage()
                && !plan.cooperative_cancel()
                && self.rounds.initial()?.is_empty(),
            "directory source requires a dedicated fresh DATA provision"
        );
        Ok(())
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn validate_directory_target(
        &self,
        fleet: Uuid,
        device: &str,
        source: &str,
    ) -> Result<()> {
        ensure!(
            self.store.issuance_scope() == (fleet, device)
                && self.peer.device == source
                && self.peer.profile == LeaseProfile::SingleOwner,
            "directory target provision differs from confirmed identity/peer/profile"
        );
        ensure!(
            self.data_routes && self.lease_clock.is_some() && self.history.is_none(),
            "directory target requires DATA-only setup provision"
        );
        let plan = self
            .transfer()
            .context("directory target transfer provision missing")?;
        ensure!(
            !plan.mcp()
                && plan.host_db().is_some()
                && plan.source_task_db().is_none()
                && plan.create_parents_below().is_none()
                && plan.retained_checkpoint_bytes().is_none(),
            "directory target requires existing parents and a fresh local host database"
        );
        #[cfg(target_os = "linux")]
        ensure!(
            plan.linux_anonymous_stage(),
            "directory target requires Linux fresh anonymous stage"
        );
        Ok(())
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn precheck_directory_offer(
        &self,
        runtime: &crate::runtime::Runtime,
        grant: &ValidatedGrant,
        offer: &super::setup::SetupOffer,
    ) -> Result<()> {
        let peer = super::setup::SetupPeer {
            device: &self.peer.device,
            expected_fingerprint: &self.peer.fingerprint,
            endpoint_slot: self.peer.slot,
            profile: self.peer.profile,
        };
        runtime.precheck_directory_offer(&self.store, grant, peer, offer)
    }
    pub(crate) fn transfer(&self) -> Option<&TransferPlan> {
        self.transfer.as_deref()
    }
    /// Return only the selected original job and local identity/peer metadata.
    /// This is not setup approval: expired DATA grants are not revived, and the
    /// separate query scope must authorize the local read against current trust.
    pub fn history_round(&self) -> Result<Option<HistoryRound>> {
        let Some(history) = &self.history else {
            return Ok(None);
        };
        let round = self.rounds.lookup(history.round_id)?;
        let database = match round.role {
            RoleFile::Source => history
                .source_task_db
                .clone()
                .context("source history database is missing")?,
            RoleFile::Target => history
                .target_db
                .clone()
                .context("target history database is missing")?,
        };
        Ok(Some((
            round.id,
            round.role,
            history.request_id,
            database,
            LocalHistoryQueryDescriptor {
                identity: self.store.clone(),
                peer: self.peer.clone(),
                job: round.proposal.job().clone(),
            },
        )))
    }

    /// Explicit local GUI/HTTP MCP action; never an automatic query.
    #[cfg(test)]
    pub(crate) fn history_mcp_fixture(
        store: Arc<IdentityStore>,
        peer: ConfiguredSetupPeer,
        job: JobSpec,
        database: PathBuf,
        ids: Vec<Uuid>,
        budget_ms: u64,
    ) -> Result<Arc<Self>> {
        let round_id = Uuid::new_v4();
        let first = *ids.first().context("test history ids empty")?;
        let retry = HistoryRetryPlan {
            request_ids: ids,
            budget_ms,
        };
        retry.validate(first, true)?;
        let round: RoundFile = serde_json::from_value(serde_json::json!({
            "id":round_id,"role":"source","job":job,
            "sourceSession":Uuid::new_v4(),"targetSession":Uuid::new_v4(),
            "chunkBytes":65536,"leaseMs":300000,
            "issuedAtMs":job.deadline_ms.saturating_sub(7300000),
            "authorizationId":Uuid::new_v4(),"keyEpoch":Uuid::new_v4()
        }))?;
        let proposal = round.materialize(LeaseProfile::SingleOwner)?;
        let rounds = super::local_rounds::LocalRoundRegistry::new(
            store.clone(),
            peer.clone(),
            None,
            false,
            vec![ProvisionedRound {
                id: round_id,
                role: RoleFile::Source,
                proposal,
                recovery: None,
                clock: None,
                dynamic: false,
                #[cfg(any(windows, target_os = "linux"))]
                directory: None,
            }],
        )?;
        Ok(Arc::new(Self {
            store,
            peer,
            rounds,
            lease_clock: None,
            data_routes: false,
            transfer: None,
            #[cfg(feature = "fleet-quic")]
            candidate_exchange: None,
            history: Some(HistoryConfig {
                mcp: true,
                round_id,
                request_id: first,
                consumption_proof: true,
                source_task_db: Some(database),
                target_db: None,
                retry: Some(retry),
            }),
        }))
    }

    pub fn mcp_history_requested(&self) -> bool {
        self.history.as_ref().is_some_and(|h| h.mcp)
    }

    pub fn history_retry_plan(&self) -> Option<&HistoryRetryPlan> {
        self.history
            .as_ref()
            .and_then(|history| history.retry.as_ref())
    }

    pub fn history_consumption_proof(&self) -> bool {
        self.history
            .as_ref()
            .is_some_and(|history| history.consumption_proof)
    }

    /// Public boolean for the binary entrypoint: does this local file request the
    /// preapproved-round MCP transfer surface? No grant/path detail is exposed.
    pub fn mcp_transfer_requested(&self) -> bool {
        self.transfer.as_ref().is_some_and(|t| t.mcp)
    }
    pub(crate) fn recovery(&self, id: Uuid) -> Option<RecoveryPlan> {
        self.rounds.recovery(id)
    }
    pub(crate) fn local_round_registry(&self) -> Arc<super::local_rounds::LocalRoundRegistry> {
        self.rounds.clone()
    }
    pub(crate) fn prepare_resume_route(
        &self,
        runtime: &Arc<crate::runtime::Runtime>,
        id: Uuid,
        prepared: PreparedSetup,
    ) -> Result<super::resume_route::PendingResumeRoute> {
        let clock = self
            .lease_clock
            .as_ref()
            .context("no local resume lease authority")?;
        let (_, _, local) = self
            .rounds()?
            .into_iter()
            .find(|(round, _, _)| *round == id)
            .context("unknown resume round")?;
        clock.validate_grant(&local.proposal)?;
        let condition = self
            .recovery(id)
            .context("no local recovery selection")?
            .condition(&local.proposal)?;
        super::resume_route::PendingResumeRoute::begin(runtime, id, prepared, local, condition)
    }
    pub(crate) fn authenticate_resumed_route(
        &self,
        runtime: &Arc<crate::runtime::Runtime>,
        pending: super::resume_route::PendingResumeRoute,
        digest: [u8; 32],
        proofs: super::resume_route::ResumeRouteProofs,
        ticket: Zeroizing<String>,
    ) -> Result<super::setup_resume::ResumeSetupLease> {
        pending.finish(
            runtime,
            digest,
            proofs,
            ticket,
            self.lease_clock
                .as_ref()
                .context("no local resume lease authority")?
                .anchor()?,
        )
    }
    pub(crate) fn lease_requested(&self) -> bool {
        self.lease_clock.is_some()
    }
    /// Separate LOCAL opt-in; neither the proof nor the relay can provide time.
    pub(crate) fn authenticate_prepared(
        &self,
        runtime: &Arc<crate::runtime::Runtime>,
        id: Uuid,
        prepared: PreparedSetup,
    ) -> Result<SetupLease> {
        let round = self.rounds.lookup(id)?;
        let clock = round
            .clock
            .as_ref()
            .context("no local lease authority configured")?;
        clock.validate_grant(&round.proposal)?;
        let role = match round.role {
            RoleFile::Source => super::protocol::Direction::SourceToTarget,
            RoleFile::Target => super::protocol::Direction::TargetToSource,
        };
        let mut owner = runtime.authenticate_fleet_setup(
            prepared,
            self.rounds.local(&round)?,
            role,
            clock.anchor()?,
        )?;
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(directory) = &round.directory {
            owner.attach_directory(runtime, directory.clone())?;
        }
        Ok(owner)
    }

    /// Materialize only the original file rounds for connection startup. Native
    /// rounds need explicit activation and are never replayed on reconnect.
    pub fn rounds(&self) -> Result<Vec<(Uuid, RoleFile, LocalSetupApproval)>> {
        self.rounds
            .initial()?
            .into_iter()
            .map(|round| Ok((round.id, round.role, self.rounds.local(&round)?)))
            .collect()
    }
}
