//! LOCAL existing source recovery history only. No target query or IO authority.
use super::{
    job::JobSpec,
    journal::{PrefixCheckpoint, RemoteAckDelivery},
    source_task_journal::{SourceRecoverySelectionRequest, select_existing_recovery_generation},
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
    /// Explicit existing lineage; no discovery or generation1 bootstrap.
    #[arg(long)]
    lineage_id: Uuid,
    /// LOCAL untrusted JSON {version:1,oldJob,checkpoint}; paths inside are never opened.
    #[arg(long)]
    selection: PathBuf,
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

pub fn run(runtime: &Runtime, args: SourceHistoryArgs) -> Result<Value> {
    ensure!(
        args.db.is_absolute() && args.selection.is_absolute(),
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
    runtime.policy.resolve(
        args.selection
            .to_str()
            .context("source selection path not UTF-8")?,
    )?;
    // Validate policy without replacing the original path: native open must
    // still reject a caller-supplied symlink/reparse or multiply linked object.
    let input = super::source_file::open_object(&args.selection, false)?;
    super::source_file::object_id(&input, false)?;
    const LIMIT: u64 = 32 * 1024;
    ensure!(
        input.metadata()?.len() <= LIMIT,
        "source selection exceeds32KiB"
    );
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "source selection exceeds32KiB");
    let selected: SelectionFile =
        serde_json::from_slice(&bytes).context("invalid untrusted source selection description")?;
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
    let observation = select_existing_recovery_generation(&args.db, &request)?;
    Ok(
        json!({"authority":false,"observationScope":"localSourceRecoveryHistory",
        "sourceJournalReadOnly":true,"schemaMigrationPerformed":false,"sourceGenerationConsumed":false,
        "targetCheckpointVerified":false,"sourceFileObserved":false,"processStoppedAuthority":false,
        "requiresFreshLocalApproval":true,"requiresBothProofs":true,
        "remoteAckDelivery":RemoteAckDelivery::Unknown,"selection":observation}),
    )
}
#[cfg(test)]
#[path = "source_history_cli_tests.rs"]
mod tests;
