//! Local source recovery review. No target query or IO authority.
use super::{
    job::{FileGrant, JobSpec, LeaseProfile},
    journal::{PrefixCheckpoint, RemoteAckDelivery},
    setup_config::{RoleFile, RoundFile},
    source_task_journal::{
        SourceRecoveryInput, SourceRecoverySelectionRequest, preview_initial_source_recovery,
        select_existing_recovery_generation,
    },
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Read, path::PathBuf};
use uuid::Uuid;

#[derive(Args)]
pub struct SourceHistoryArgs {
    /// EXISTING private SOURCE task database, not target hostDb.
    #[arg(long)]
    db: PathBuf,
    /// Explicit local lineage; no discovery.
    #[arg(long)]
    lineage_id: Uuid,
    /// LOCAL untrusted JSON {version:1,oldJob,checkpoint}; paths inside are never opened.
    #[arg(
        long,
        required_unless_present = "proposal",
        conflicts_with = "proposal"
    )]
    selection: Option<PathBuf>,
    /// LOCAL unsigned nextRecoveryProposal object from fleet-inventory; review only.
    #[arg(long)]
    proposal: Option<PathBuf>,
    /// Verify an explicit generation-one proposal for a lineage not yet recorded.
    #[arg(long, requires = "proposal", conflicts_with = "selection")]
    bootstrap: bool,
    /// Bounded contiguous history observation, default64, hard cap1024.
    #[arg(long, default_value_t = 64)]
    max_generations: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectionFile {
    version: u16,
    old_job: JobSpec,
    checkpoint: PrefixCheckpoint,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProposalFile {
    version: u16,
    authority: bool,
    observation_scope: String,
    lease_profile: String,
    job_digest: [u8; 32],
    grant_digest: [u8; 32],
    resume_condition_digest: [u8; 32],
    proposed_grant: FileGrant,
    source_round: RoundFile,
}

impl ProposalFile {
    fn source_selection(
        self,
        lineage_id: Uuid,
    ) -> Result<(SelectionFile, SourceRecoveryInput, Value)> {
        ensure!(
            self.version == 1
                && !self.authority
                && self.observation_scope == "localUnapprovedRecoveryProposal"
                && self.lease_profile == "singleOwner"
                && self.source_round.role == RoleFile::Source
                && !self.source_round.id.is_nil(),
            "invalid source recovery proposal envelope"
        );
        let grant = self.source_round.materialize(LeaseProfile::SingleOwner)?;
        let condition = self
            .source_round
            .recovery_condition(&grant)?
            .context("source proposal needs a recovery condition")?;
        ensure!(
            grant.job().digest()? == self.job_digest
                && grant.digest() == self.grant_digest
                && *grant.grant() == self.proposed_grant
                && condition.digest() == self.resume_condition_digest,
            "source proposal digests or grant disagree with source round"
        );
        let recovery = self
            .source_round
            .recovery
            .context("source recovery selection missing")?;
        ensure!(
            recovery.lineage_id == Some(lineage_id),
            "source proposal lineage mismatch"
        );
        let input = recovery.source_history_input(&grant)?;
        let selection = SelectionFile {
            version: 1,
            old_job: recovery.old_job,
            checkpoint: recovery.checkpoint,
        };
        // Only the source round is checked here. Target and relay must review their own.
        Ok((
            selection,
            input,
            json!({
                "roundId": self.source_round.id, "generation": recovery.generation,
                "jobDigest": self.job_digest, "grantDigest": self.grant_digest,
                "resumeConditionDigest": self.resume_condition_digest,
            }),
        ))
    }
}

pub fn run(runtime: &Runtime, args: SourceHistoryArgs) -> Result<Value> {
    let (path, proposal) = match (&args.selection, &args.proposal) {
        (Some(path), None) => (path, false),
        (None, Some(path)) => (path, true),
        _ => anyhow::bail!("select exactly one source selection or proposal file"),
    };
    ensure!(
        !args.bootstrap || proposal,
        "source bootstrap requires a proposal"
    );
    ensure!(
        args.db.is_absolute() && path.is_absolute(),
        "source history paths must be absolute"
    );
    ensure!(
        !args.lineage_id.is_nil() && (1..=1024).contains(&args.max_generations),
        "source history identity/budget invalid"
    );
    runtime.policy.resolve(
        args.db
            .to_str()
            .context("source history DB path not UTF-8")?,
    )?;
    runtime
        .policy
        .resolve(path.to_str().context("source selection path not UTF-8")?)?;
    // Validate policy without replacing the original path: native open must
    // still reject a caller-supplied symlink/reparse or multiply linked object.
    let input = super::source_file::open_object(path, false)?;
    super::source_file::object_id(&input, false)?;
    // The proposal repeats both job paths across three role descriptions.
    let limit = if proposal { 256 * 1024 } else { 32 * 1024 };
    ensure!(
        input.metadata()?.len() <= limit,
        "source review input exceeds byte limit"
    );
    let mut bytes = Vec::new();
    input.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "source review input exceeds byte limit"
    );
    let (selected, proposed) = if proposal {
        let envelope: ProposalFile =
            serde_json::from_slice(&bytes).context("invalid untrusted source recovery proposal")?;
        let (selection, recovery, binding) = envelope.source_selection(args.lineage_id)?;
        (selection, Some((recovery, binding)))
    } else {
        (
            serde_json::from_slice(&bytes)
                .context("invalid untrusted source selection description")?,
            None,
        )
    };
    ensure!(
        selected.version == 1,
        "unsupported source selection description version"
    );
    selected
        .checkpoint
        .validate_description(&selected.old_job)?;
    let request = SourceRecoverySelectionRequest {
        lineage_id: args.lineage_id,
        job_digest: selected.old_job.digest()?,
        transfer_id: selected.old_job.transfer_id,
        file_id: selected.old_job.file_id,
        idempotency_key: selected.old_job.idempotency_key.clone(),
        checkpoint_bytes: selected.checkpoint.bytes(),
        checkpoint_sha256: selected.checkpoint.sha256(),
        max_generations: args.max_generations,
    };
    let mut out = json!({"authority":false,"observationScope":"localSourceRecoveryHistory",
        "sourceJournalReadOnly":true,"schemaMigrationPerformed":false,"sourceGenerationConsumed":false,
        "targetCheckpointVerified":false,"sourceFileObserved":false,"processStoppedAuthority":false,
        "requiresFreshLocalApproval":true,"requiresBothProofs":true,
        "remoteAckDelivery":RemoteAckDelivery::Unknown});
    if args.bootstrap {
        let (input, binding) = proposed.context("source bootstrap requires a proposal")?;
        preview_initial_source_recovery(&args.db, &input)?;
        out["observationScope"] = json!("localSourceRecoveryBootstrap");
        out["bootstrap"] =
            json!({"lineageId": input.lineage_id, "historyRows": 0, "nextGeneration": 1});
        out["checkedSourceProposal"] = binding;
        return Ok(out);
    }
    let observation = select_existing_recovery_generation(&args.db, &request)?;
    if let Some((input, binding)) = proposed {
        ensure!(
            input.generation == observation.next_generation,
            "source proposal generation is not the next recorded generation"
        );
        out["checkedSourceProposal"] = binding;
    }
    out["selection"] = serde_json::to_value(observation)?;
    Ok(out)
}
#[cfg(test)]
#[path = "source_history_cli_tests.rs"]
mod tests;
