//! Pure, explicitly requested LOCAL next-recovery proposal construction.
//! A proposal is neither local approval nor a live lease/receiver. No IO occurs here.
use super::{
    checkpoint_readback::RecoveryDraftObservation,
    issuance::{self, ProposalOptions},
    job::{LeaseProfile, ValidatedGrant},
    protocol::MAX_DATA,
    resume_condition::ResumeProposal,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use uuid::Uuid;

/// Operator-selected local generation and NEW job time window; never inferred
/// from a peer or a historical task row. No wall clock is read by this builder.
#[derive(Clone, Copy, Debug)]
pub struct RecoveryProposalOptions {
    pub lineage_id: Uuid,
    pub generation: u64,
    pub issued_at_ms: u64,
    pub duration_ms: u64,
    pub chunk_bytes: u32,
    pub max_prefix_bytes: u64,
}
impl RecoveryProposalOptions {
    /// Validate explicit choices before the CLI opens any database.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.lineage_id.is_nil() && (1..=i64::MAX as u64).contains(&self.generation),
            "next proposal needs explicit non-nil lineage and positive bounded generation"
        );
        ensure!(
            self.issued_at_ms > 0 && (1..=300_000).contains(&self.duration_ms),
            "next proposal needs positive explicit issue time and duration at most300000ms"
        );
        self.issued_at_ms
            .checked_add(self.duration_ms)
            .context("next proposal deadline overflow")?;
        ensure!(
            (1..=MAX_DATA).contains(&(self.chunk_bytes as usize)),
            "next proposal chunk outside protocol bounds"
        );
        ensure!(
            self.max_prefix_bytes <= 1u64 << 30,
            "next proposal prefix budget exceeds1GiB"
        );
        Ok(())
    }
}

/// Typed proposal built only from an actual local original-object readback.
/// Exported JSON is descriptive and cannot restore this object or any live owner.
/// ```compile_fail
/// let _: ferroc::fleet::recovery_proposal::ProposedRecovery =
///     serde_json::from_str("{}").unwrap();
/// ```
pub struct ProposedRecovery {
    grant: ValidatedGrant,
    condition: ResumeProposal,
    value: Value,
}
impl ProposedRecovery {
    pub fn grant(&self) -> &ValidatedGrant {
        &self.grant
    }
    pub fn condition(&self) -> &ResumeProposal {
        &self.condition
    }
    pub fn to_value(&self) -> Value {
        self.value.clone()
    }
}

/// Generates exactly one shared unsigned proposal. BOTH local roles must review
/// and approve it independently; random IDs are not durable retry idempotency.
/// An explicitly selected NEW deadline does not mutate or renew the old job.
pub fn propose_next(
    observed: &RecoveryDraftObservation,
    options: RecoveryProposalOptions,
) -> Result<ProposedRecovery> {
    propose_next_with_policy(observed, options, false, false)
}

/// Propose a fresh grant and job identity without extending the old job deadline.
/// The role descriptions explicitly require that same fixed deadline at load.
pub fn propose_within_old_deadline(
    observed: &RecoveryDraftObservation,
    options: RecoveryProposalOptions,
) -> Result<ProposedRecovery> {
    propose_next_with_policy(observed, options, true, false)
}

/// Prepare an explicit bounded operation step. Its key survives regenerating a
/// proposal, but every candidate still needs fresh, exact bilateral proofs.
pub fn propose_for_operation(
    observed: &RecoveryDraftObservation,
    options: RecoveryProposalOptions,
) -> Result<ProposedRecovery> {
    propose_next_with_policy(observed, options, true, true)
}

const OPERATION_KEY_PREFIX: &str = "resume-op-v1:";

fn operation_key(lineage: Uuid, generation: u64) -> String {
    format!("{OPERATION_KEY_PREFIX}{}:{generation}", lineage.simple())
}

/// The reserved key family cannot be relabelled or downgraded by a local
/// recovery descriptor. Historical manual jobs use unreserved keys.
pub(super) fn validate_operation_keys(
    old: &str,
    new: &str,
    lineage: Uuid,
    generation: u64,
) -> Result<bool> {
    if !old.starts_with(OPERATION_KEY_PREFIX) && !new.starts_with(OPERATION_KEY_PREFIX) {
        return Ok(false);
    }
    ensure!(
        !lineage.is_nil() && generation > 0 && new == operation_key(lineage, generation),
        "recovery operation key differs from lineage or generation"
    );
    ensure!(
        if generation == 1 {
            !old.starts_with(OPERATION_KEY_PREFIX)
        } else {
            old == operation_key(lineage, generation - 1)
        },
        "recovery operation predecessor is not the preceding step"
    );
    Ok(true)
}

fn propose_next_with_policy(
    observed: &RecoveryDraftObservation,
    options: RecoveryProposalOptions,
    retain_job_deadline: bool,
    bind_operation: bool,
) -> Result<ProposedRecovery> {
    options.validate()?;
    ensure!(
        observed.checkpoint().bytes() <= options.max_prefix_bytes,
        "next proposal checkpoint exceeds local budget"
    );
    let old = observed.old_job();
    let expires_at_ms = options
        .issued_at_ms
        .checked_add(options.duration_ms)
        .context("next proposal deadline overflow")?;
    let job_deadline_ms = if retain_job_deadline {
        ensure!(
            expires_at_ms <= old.deadline_ms,
            "bounded recovery lease exceeds the original job deadline"
        );
        old.deadline_ms
    } else {
        expires_at_ms
    };
    let mut job = old.clone();
    job.transfer_id = Uuid::new_v4();
    job.file_id = Uuid::new_v4();
    job.idempotency_key = if bind_operation {
        operation_key(options.lineage_id, options.generation)
    } else {
        format!("resume-{}", Uuid::new_v4())
    };
    validate_operation_keys(
        &old.idempotency_key,
        &job.idempotency_key,
        options.lineage_id,
        options.generation,
    )?;
    job.deadline_ms = job_deadline_ms;
    let grant = issuance::propose(
        job,
        ProposalOptions {
            source_session: Uuid::new_v4(),
            target_session: Uuid::new_v4(),
            profile: LeaseProfile::SingleOwner,
            issued_at_ms: options.issued_at_ms,
            lease_ms: options.duration_ms,
            chunk_bytes: options.chunk_bytes,
        },
    )?;
    let condition = ResumeProposal::build(old, observed.checkpoint(), &grant)?;
    let b = &grant.grant().binding;
    let mut recovery = json!({
        "oldJob": old, "checkpoint": observed.checkpoint(),
        "maxPrefixBytes": options.max_prefix_bytes,
        "lineageId": options.lineage_id, "generation": options.generation,
    });
    if retain_job_deadline {
        recovery["retainJobDeadline"] = json!(true);
    }
    let source_round = json!({
        "id": Uuid::new_v4(), "role": "source", "job": grant.job(),
        "sourceSession": b.source_session, "targetSession": b.target_session,
        "authorizationId": b.authorization_id, "keyEpoch": b.key_epoch,
        "issuedAtMs": options.issued_at_ms, "leaseMs": options.duration_ms,
        "chunkBytes": options.chunk_bytes, "recovery": recovery,
    });
    let mut target_round = source_round.clone();
    target_round["role"] = json!("target");
    target_round["recovery"]["stoppedOwner"] = json!(observed.observed_owner());
    target_round["recovery"]["revision"] = json!(observed.observed_revision());
    let value = json!({
        "version": 1,
        "authority": false, "observationScope": "localUnapprovedRecoveryProposal",
        "localRoleApproved": false, "signaturesPresent": false,
        "sourceLineageChecked": false, "processStoppedAuthority": false,
        "requiresFreshLocalApproval": true, "requiresBothProofs": true,
        "leaseProfile": "singleOwner",
        "jobDigest": grant.job().digest()?, "grantDigest": grant.digest(),
        "resumeConditionDigest": condition.digest(),
        "proposedGrant": grant.grant(),
        "sourceRound": source_round, "targetRound": target_round,
        "relayRound": source_round,
    });
    Ok(ProposedRecovery {
        grant,
        condition,
        value,
    })
}
