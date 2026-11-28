//! Read-only native operator review of a fresh local job description.
//! A file/summary is not approval. Only an explicit local confirm may call
//! `admit`; requests, HTTP MCP credentials and wire frames have no such route.
use super::{
    issuance::{ProposalOptions, propose},
    job::{JOB_VERSION, JobSpec, LeaseProfile, RoutePolicy, ValidatedGrant},
    local_rounds::LocalRoundAdmission,
    protocol::device_digest,
    setup_config::{RoleFile, RoundFile},
    setup_lease::ApprovedLocalClock,
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Description {
    version: u16,
    source_device_id: String,
    target_device_id: String,
    clock_uncertainty_ms: u64,
    round: RoundFile,
}
/// Human-facing description only. File content/size are caller observations;
/// actual source/target admission still verifies the approved job independently.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DraftRequest {
    version: u16,
    fleet_id: Uuid,
    source_device_id: String,
    target_device_id: String,
    source_path: String,
    destination_path: String,
    bytes_total: u64,
    sha256: String,
    idempotency_key: String,
    timeout_ms: u64,
    clock_uncertainty_ms: u64,
    #[serde(default)]
    overwrite: bool,
    pre_image_sha256: Option<String>,
}

/// Generate ONE unsigned proposal from a local request; share its exact output.
/// Re-running generates different identities, never an idempotent transfer retry.
pub fn draft_request(path: &Path) -> Result<Value> {
    super::fence::local_path(path)?;
    let raw = super::setup_config::read_bounded(path)?;
    let request: DraftRequest = serde_json::from_slice(&raw).context("invalid operator request")?;
    ensure!(request.version == 1, "unsupported operator request version");
    ensure!(
        (1..=300_000).contains(&request.timeout_ms),
        "operator timeout outside1..=300000ms"
    );
    ensure!(
        (1..=super::lease::MAX_CLOCK_DIVERGENCE_MS).contains(&request.clock_uncertainty_ms),
        "operator clock uncertainty outside1..=2000ms"
    );
    let now = epoch_ms()?;
    let issued = now
        .checked_sub(request.clock_uncertainty_ms)
        .context("operator clock underflow")?;
    let deadline = now
        .checked_add(request.timeout_ms)
        .context("operator deadline overflow")?;
    let job = JobSpec {
        version: JOB_VERSION,
        fleet_id: request.fleet_id,
        source_device: device_digest(&request.source_device_id)?,
        target_device: device_digest(&request.target_device_id)?,
        transfer_id: Uuid::new_v4(),
        file_id: Uuid::new_v4(),
        source_path: request.source_path,
        destination_path: request.destination_path,
        bytes_total: request.bytes_total,
        sha256: parse_sha(&request.sha256)?,
        overwrite: request.overwrite,
        pre_image_sha256: request
            .pre_image_sha256
            .as_deref()
            .map(parse_sha)
            .transpose()?,
        route: RoutePolicy::RelayOnly,
        deadline_ms: deadline,
        idempotency_key: request.idempotency_key,
    };
    let proposal = propose(
        job,
        ProposalOptions {
            source_session: Uuid::new_v4(),
            target_session: Uuid::new_v4(),
            profile: LeaseProfile::SingleOwner,
            issued_at_ms: issued,
            lease_ms: deadline - issued,
            chunk_bytes: 65536,
        },
    )?;
    let value = review_card(
        &proposal,
        Uuid::new_v4(),
        "source",
        &request.source_device_id,
        &request.target_device_id,
        request.clock_uncertainty_ms,
    );
    let candidate = ApprovalCandidate::decode(&serde_json::to_vec(&value)?)?;
    render_draft(&candidate, request.timeout_ms)
}
/// Descriptive operator view, not a lease, capability, or serializable approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalSummary {
    pub round_id: Uuid,
    pub role: RoleFile,
    pub source_device_id: String,
    pub target_device_id: String,
    pub source_path: String,
    pub destination_path: String,
    pub bytes_total: u64,
    pub sha256: String,
    pub overwrite: bool,
    pub pre_image_sha256: Option<String>,
    pub grant_digest: String,
    pub expires_at_ms: u64,
    pub clock_uncertainty_ms: u64,
}
/// The exact reviewed values are held in memory. Confirmation never reopens the
/// input file or derives a grant/time from a peer. No Clone or Deserialize.
pub struct ApprovalCandidate {
    summary: ApprovalSummary,
    grant: super::job::ValidatedGrant,
}
impl ApprovalCandidate {
    pub fn load(path: &Path) -> Result<Self> {
        super::fence::local_path(path)?;
        let raw = super::setup_config::read_bounded(path)?;
        Self::decode(&raw)
    }
    fn decode(raw: &[u8]) -> Result<Self> {
        ensure!(raw.len() <= 64 * 1024, "operator description exceeds64KiB");
        let file: Description =
            serde_json::from_slice(raw).context("invalid operator job description")?;
        ensure!(
            file.version == 1,
            "unsupported operator description version"
        );
        ensure!(
            (1..=super::lease::MAX_CLOCK_DIVERGENCE_MS).contains(&file.clock_uncertainty_ms),
            "operator clock uncertainty outside1..=2000ms"
        );
        ensure!(!file.round.id.is_nil(), "nil operator round id");
        let grant = file.round.materialize(LeaseProfile::SingleOwner)?;
        ensure!(
            file.round.recovery_condition(&grant)?.is_none(),
            "operator approval supports fresh jobs only"
        );
        ensure!(
            device_digest(&file.source_device_id)? == grant.job().source_device
                && device_digest(&file.target_device_id)? == grant.job().target_device,
            "operator device labels differ from the exact grant"
        );
        let now = epoch_ms()?;
        ensure!(
            now >= grant.grant().issued_at_ms && now < grant.grant().expires_at_ms,
            "operator grant not currently issued/live"
        );
        let job = grant.job();
        let summary = ApprovalSummary {
            round_id: file.round.id,
            role: file.round.role,
            source_device_id: file.source_device_id,
            target_device_id: file.target_device_id,
            source_path: job.source_path.clone(),
            destination_path: job.destination_path.clone(),
            bytes_total: job.bytes_total,
            sha256: hex(&job.sha256),
            overwrite: job.overwrite,
            pre_image_sha256: job.pre_image_sha256.as_ref().map(|digest| hex(digest)),
            grant_digest: hex(&grant.digest()),
            expires_at_ms: grant.grant().expires_at_ms,
            clock_uncertainty_ms: file.clock_uncertainty_ms,
        };
        Ok(Self { summary, grant })
    }
    pub fn summary(&self) -> &ApprovalSummary {
        &self.summary
    }
    /// A native operator explicitly confirms THIS reviewed description. This is
    /// an initial clock decision for this fresh job, never a grant refresh.
    pub fn admit(self, runtime: &Arc<Runtime>) -> Result<LocalRoundAdmission> {
        let clock =
            ApprovedLocalClock::single_owner_system_clock(self.summary.clock_uncertainty_ms)?;
        runtime.approve_fleet_fresh_round(
            self.summary.round_id,
            self.summary.role,
            self.grant,
            clock,
        )
    }
}
/// Produce unapproved handoff objects for one exact live description.
/// The outer wrapper is neither a GUI card nor a relay configuration.
pub fn draft_pair(path: &Path) -> Result<Value> {
    let candidate = ApprovalCandidate::load(path)?;
    let ttl =
        (candidate.grant.grant().expires_at_ms - candidate.grant.grant().issued_at_ms).min(300_000);
    render_draft(&candidate, ttl)
}
fn render_draft(candidate: &ApprovalCandidate, ttl_ms: u64) -> Result<Value> {
    let summary = candidate.summary();
    let source_card = review_card(
        &candidate.grant,
        summary.round_id,
        "source",
        &summary.source_device_id,
        &summary.target_device_id,
        summary.clock_uncertainty_ms,
    );
    let target_card = review_card(
        &candidate.grant,
        summary.round_id,
        "target",
        &summary.source_device_id,
        &summary.target_device_id,
        summary.clock_uncertainty_ms,
    );
    for value in [&source_card, &target_card] {
        ensure!(
            serde_json::to_vec_pretty(value)?.len() < 64 * 1024,
            "generated operator description exceeds 64 KiB"
        );
    }
    Ok(json!({
        "version": 1,
        "authority": false,
        "observationScope": "localUnapprovedOperatorDraft",
        "requiresIndependentLocalApproval": true,
        "requiresSeparateRelayApproval": true,
        "grantDigest": summary.grant_digest,
        "sourceCard": source_card,
        "targetCard": target_card,
        "expiresAtMs": summary.expires_at_ms,
        "sourceContentVerified": false,
        "relayConfig": {
            "version": 1,
            "approvals": [{
                "sourceDeviceId": summary.source_device_id,
                "targetDeviceId": summary.target_device_id,
                "round": source_card["round"],
                "profile": "singleOwner",
                "ttlMs": ttl_ms,
            }]
        },
        "sendFile": {
            "name": "send_file",
            "arguments": {
                "sourceDeviceId": summary.source_device_id,
                "targetDeviceId": summary.target_device_id,
                "sourcePath": summary.source_path,
                "destinationPath": summary.destination_path,
                "idempotencyKey": candidate.grant.job().idempotency_key,
                "timeoutMs": ttl_ms,
            }
        },
    }))
}

fn review_card(
    grant: &ValidatedGrant,
    id: Uuid,
    role: &str,
    source: &str,
    target: &str,
    uncertainty: u64,
) -> Value {
    let raw = grant.grant();
    let binding = &raw.binding;
    json!({
        "version": 1, "sourceDeviceId": source, "targetDeviceId": target,
        "clockUncertaintyMs": uncertainty,
        "round": {
            "id": id, "role": role, "job": grant.job(),
            "sourceSession": binding.source_session, "targetSession": binding.target_session,
            "chunkBytes": raw.chunk_bytes, "issuedAtMs": raw.issued_at_ms,
            "leaseMs": raw.expires_at_ms - raw.issued_at_ms,
            "authorizationId": binding.authorization_id, "keyEpoch": binding.key_epoch,
        }
    })
}
fn parse_sha(value: &str) -> Result<[u8; 32]> {
    ensure!(
        value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "operator SHA256 requires64hex characters"
    );
    let mut digest = [0; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)?;
    }
    Ok(digest)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn epoch_ms() -> Result<u64> {
    u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())
        .context("operator local clock overflow")
}

#[cfg(test)]
#[path = "operator_approval_tests.rs"]
mod tests;
