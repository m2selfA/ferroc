//! LOCAL read-only fleet obligation view. No admission, release, transfer,
//! deletion or network: it only reports what the database already records and
//! what the bounded inventory scan observed.
#[cfg(test)]
#[path = "inventory_cli_tests.rs"]
mod tests;

use super::{inventory::InventoryLimits, journal::JobKey};
use crate::runtime::Runtime;
use anyhow::{Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Args, Default)]
pub struct InventoryArgs {
    /// Absolute path to an EXISTING private host database.
    #[arg(long)]
    db: PathBuf,
    /// LOCAL root whose stage obligations are checked (repeatable).
    #[arg(long, required = true)]
    root: Vec<PathBuf>,
    /// Read an existing DB without schema/mode changes and describe local disposal options.
    /// This plan never recovers owners, deletes files or releases debt.
    #[arg(long, conflicts_with = "recovery_draft")]
    disposal_plan: bool,
    /// Explicit LOCAL job digest whose retained prefix is observed, not recovered.
    #[arg(long, requires_all = ["expected_owner", "expected_revision"])]
    recovery_draft: Option<String>,
    /// Exact persisted owner selector. This is NOT proof that a process stopped.
    #[arg(long, requires = "recovery_draft")]
    expected_owner: Option<uuid::Uuid>,
    /// Exact persisted row revision selector; the observation never increments it.
    #[arg(long, requires = "recovery_draft")]
    expected_revision: Option<u64>,
    /// Read budget for this prefix observation (default64MiB, hard cap1GiB).
    #[arg(long, requires = "recovery_draft")]
    max_prefix_bytes: Option<u64>,
    /// Build one unsigned NEXT-job proposal after the fresh local prefix read.
    #[arg(long, requires_all = ["recovery_draft", "lineage_id", "generation", "next_issued_at_ms", "next_duration_ms"])]
    propose_next: bool,
    /// Explicit source-history lineage selection, not inferred or approved here.
    #[arg(long, requires = "propose_next")]
    lineage_id: Option<uuid::Uuid>,
    #[arg(long, requires = "propose_next")]
    generation: Option<u64>,
    /// Operator-selected new grant issue epoch; this command reads no clock.
    #[arg(long, requires = "propose_next")]
    next_issued_at_ms: Option<u64>,
    /// NEW job/grant fixed duration, 1..=300000ms; does not renew the old job.
    #[arg(long, requires = "propose_next")]
    next_duration_ms: Option<u64>,
    /// Next proposal DATA chunk (default65536), within the existing protocol cap.
    #[arg(long, requires = "propose_next")]
    next_chunk_bytes: Option<u32>,
    /// Keep the original job deadline; the new lease must fit without extension.
    #[arg(long, requires = "propose_next")]
    retain_job_deadline: bool,
    /// Bind this step to the explicit lineage and generation across fresh proposals.
    #[arg(long, requires = "retain_job_deadline")]
    bind_recovery_operation: bool,
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn parse_digest(text: &str) -> Result<[u8; 32]> {
    ensure!(
        text.len() == 64 && text.is_ascii(),
        "digest must be64 ASCII hex characters"
    );
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)
            .map_err(|_| anyhow::anyhow!("digest must be64 ASCII hex characters"))?;
    }
    Ok(out)
}

/// Opens the SAME host/database the agent uses, but only reads. The host stays
/// paused: nothing here admits, resumes, publishes or releases anything.
pub fn run(runtime: &Runtime, args: InventoryArgs) -> Result<Value> {
    ensure!(args.db.is_absolute(), "database path must be absolute");
    for root in &args.root {
        ensure!(root.is_absolute(), "root must be absolute");
    }
    let selection = match (
        args.recovery_draft.as_deref(),
        args.expected_owner,
        args.expected_revision,
    ) {
        (None, None, None) if args.max_prefix_bytes.is_none() => None,
        (Some(digest), Some(owner), Some(revision)) => {
            let budget = args.max_prefix_bytes.unwrap_or(64 * 1024 * 1024);
            ensure!(
                !owner.is_nil() && revision > 0,
                "draft needs an explicit non-nil owner and positive revision"
            );
            ensure!(budget <= 1u64 << 30, "recovery draft budget exceeds1GiB");
            Some((parse_digest(digest)?, owner, revision, budget))
        }
        _ => anyhow::bail!(
            "recovery draft needs digest, expected owner and expected revision together"
        ),
    };
    ensure!(
        !args.bind_recovery_operation || (args.propose_next && args.retain_job_deadline),
        "binding a recovery operation requires retaining the original job deadline"
    );
    let proposal_options = match (
        args.propose_next,
        args.lineage_id,
        args.generation,
        args.next_issued_at_ms,
        args.next_duration_ms,
    ) {
        (false, None, None, None, None)
            if args.next_chunk_bytes.is_none() && !args.retain_job_deadline =>
        {
            None
        }
        (true, Some(lineage_id), Some(generation), Some(issued_at_ms), Some(duration_ms)) => {
            ensure!(
                selection.is_some(),
                "next proposal requires an exact recovery draft selection"
            );
            let options = super::recovery_proposal::RecoveryProposalOptions {
                lineage_id,
                generation,
                issued_at_ms,
                duration_ms,
                chunk_bytes: args.next_chunk_bytes.unwrap_or(65536),
                max_prefix_bytes: args.max_prefix_bytes.unwrap_or(64 * 1024 * 1024),
            };
            options.validate()?;
            Some(options)
        }
        _ => anyhow::bail!(
            "next proposal requires propose-next, lineage-id, generation, next-issued-at-ms and next-duration-ms together"
        ),
    };
    if args.disposal_plan {
        ensure!(
            selection.is_none() && proposal_options.is_none(),
            "disposal plan cannot be combined with a recovery draft or proposal"
        );
        return runtime.plan_fleet_disposal(&args.db, &args.root);
    }
    let host = runtime.open_fleet_host(&args.db, InventoryLimits::default())?;
    let result = (|| -> Result<Value> {
        let report = host.inventory()?;
        let (recorded_bytes, recorded_slots) = report.recorded_usage();
        let findings: Vec<Value> = report
            .findings()
            .iter()
            .map(|f| json!({"kind": format!("{:?}", f.kind), "path": f.path.display().to_string()}))
            .collect();
        let rows = host.obligations()?;
        let draft = if let Some((digest, owner, revision, budget)) = selection {
            // Additional local selection scope; the actual Runtime policy is
            // still enforced independently by the original-object readback.
            let declared = crate::config::Policy::new(args.root.clone(), false)?;
            let row = rows
                .iter()
                .find(|row| row.job().digest().is_ok_and(|actual| actual == digest))
                .ok_or_else(|| anyhow::anyhow!("no obligation with that digest"))?;
            declared.resolve(&row.job().destination_path)?;
            let stage = row
                .stage()
                .ok_or_else(|| anyhow::anyhow!("draft stage missing"))?;
            declared.resolve(
                stage
                    .path()
                    .to_str()
                    .ok_or_else(|| anyhow::anyhow!("draft stage path is not UTF-8"))?,
            )?;
            Some(host.observe_recovery_draft(
                &JobKey::from_job(row.job()),
                owner,
                revision,
                budget,
            )?)
        } else {
            None
        };
        let mut obligations = Vec::new();
        for row in rows {
            let stage = row.stage();
            // Read-only reconciliation view: says whether an absence release would be
            // ELIGIBLE, never grants or performs one.
            let reconciliation = host
                .inspect_allocation(&JobKey::from_job(row.job()))
                .ok()
                .map(|r| {
                    json!({
                        "state": format!("{:?}", r.state()),
                        "databaseMatches": r.database_matches(),
                        "originStopped": r.origin_stopped(),
                        "eligibleForAbsenceRelease": r.eligible_for_absence_release(),
                        "fingerprint": hex(&r.fingerprint()),
                    })
                });
            obligations.push(json!({
                "digest": hex(&row.job().digest()?),
                "phase": format!("{:?}", row.phase()),
                "owner": row.owner().to_string(),
                "revision": row.revision(),
                "stagePath": stage.map(|s| s.path().display().to_string()),
                "reservedBytes": stage.map_or(0, |s| s.reserved_bytes()),
                "disposal": row.disposal(),
                "hasReceipt": row.receipt().is_some(),
                "reconciliation": reconciliation,
            }));
        }
        let mut out = json!({
            "authority": false,
            "complete": report.complete(),
            "recordedBytes": recorded_bytes,
            "recordedSlots": recorded_slots,
            "entriesSeen": report.entries_seen(),
            "findings": findings,
            "obligations": obligations,
        });
        if let Some(observation) = draft {
            if let Some(options) = proposal_options {
                let proposal = if args.bind_recovery_operation {
                    super::recovery_proposal::propose_for_operation(&observation, options)?
                } else if args.retain_job_deadline {
                    super::recovery_proposal::propose_within_old_deadline(&observation, options)?
                } else {
                    super::recovery_proposal::propose_next(&observation, options)?
                };
                out["nextRecoveryProposal"] = proposal.to_value();
            }
            out["recoveryDraft"] = json!({
                "authority": false,
                "observationScope": "localRetainedReadSequence",
                "snapshot": false,
                "processStoppedAuthority": false,
                "sourceLineageChecked": false,
                "newGrantIssued": false,
                "requiresFreshLocalApproval": true,
                "requiresBothProofs": true,
                "observation": observation,
            });
        }
        Ok(out)
    })();
    match (result, host.close()) {
        (result, Ok(())) => result,
        (_, Err(error)) => Err(error.context("inventory host close failed")),
    }
}
