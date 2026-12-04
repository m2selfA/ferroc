//! LOCAL explicit recovery of a STOPPED owner's absent allocation.
//!
//! Two separate, explicit steps, both local and both requiring the database to be
//! free of a live owner. Step one is `--recover-owner <uuid>`: metadata ownership
//! takeover from a stopped owner. Step two is `--release --digest <hex>`: retire an
//! allocation whose stage object is CONFIRMED ABSENT. A separate Windows-only
//! --discard-empty-stage disposes an empty v3 object. --discard-stage requires
//! exact content length/SHA approval for a nonempty v3 object. Both retain the
//! original handle then require fresh absence. No receiving-state deletion,
//! DATA admission, publication or peer communication.
#[cfg(test)]
#[path = "release_cli_tests.rs"]
mod tests;

use super::{journal::JobKey, reconcile::AbsenceApproval};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Args, Default)]
pub struct ReleaseArgs {
    /// Absolute path to an EXISTING private host database.
    #[arg(long)]
    db: PathBuf,
    /// LOCAL root whose stage obligations are checked (repeatable).
    #[arg(long, required = true)]
    root: Vec<PathBuf>,
    /// Step 1: take over metadata ownership from this STOPPED owner.
    #[arg(long)]
    recover_owner: Option<Uuid>,
    /// Step 2: retire the absent allocation of `--digest`.
    #[arg(long)]
    release: bool,
    /// Job digest (hex) of the obligation to release.
    #[arg(long)]
    digest: Option<String>,
    /// Optional extra guard: must equal the FRESH observation made in this run.
    /// A fingerprint from an earlier process can never match, because it binds the
    /// owning fence instance, which changes whenever the owning process changes.
    #[arg(long)]
    fingerprint: Option<String>,
    /// Windows only: permanently remove the recorded EMPTY pre-DATA named stage,
    /// then re-observe absence and release. Refuses receive/commit/anonymous states.
    #[arg(long, group = "discard_mode", requires_all = ["release", "recover_owner", "digest", "expected_revision", "expected_file_id"], conflicts_with_all = ["fingerprint", "discard_stage"])]
    discard_empty_stage: bool,
    /// Windows only: permanently discard exact approved NONEMPTY pre-DATA
    /// stage content (1..=1GiB). This is not approval of JobSpec's final hash.
    #[arg(long, group = "discard_mode", requires_all = ["release", "recover_owner", "digest", "expected_revision", "expected_file_id", "expected_bytes", "expected_sha256"], conflicts_with_all = ["fingerprint", "discard_empty_stage"])]
    discard_stage: bool,
    /// Reviewed length of the actual stage, not the allocated/final transfer size.
    #[arg(long, requires = "discard_mode")]
    expected_bytes: Option<u64>,
    /// Reviewed full SHA-256 of the actual stage's sole default data stream.
    #[arg(long, requires = "discard_mode")]
    expected_sha256: Option<String>,
    /// Windows only: persist disposal intent for unsealed v4 receiving residue,
    /// then dispose exactly approved content. Use intent ID to continue a prior attempt.
    #[arg(long, group="discard_mode", requires_all=["release","recover_owner","digest","expected_revision","expected_file_id","expected_bytes","expected_sha256"], conflicts_with_all=["discard_empty_stage","discard_stage","fingerprint","confirm_disposal_absence"])]
    discard_received_stage: bool,
    /// Explicitly finalize a previously approved disposal whose stage is now absent.
    #[arg(long, group="discard_mode", requires_all=["release","recover_owner","digest","expected_revision","expected_file_id","expected_bytes","expected_sha256","disposal_intent"], conflicts_with_all=["discard_empty_stage","discard_stage","fingerprint","discard_received_stage"])]
    confirm_disposal_absence: bool,
    /// Persisted disposal intent ID; never inferred from an absent pathname.
    #[arg(long, requires = "discard_mode")]
    disposal_intent: Option<Uuid>,
    /// Persisted revision from the reviewed plan, before owner recovery.
    #[arg(long, requires = "discard_mode")]
    expected_revision: Option<u64>,
    /// Exact recorded stage file ID from the reviewed plan.
    #[arg(long, requires = "discard_mode")]
    expected_file_id: Option<String>,
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn parse32(text: &str, what: &str) -> Result<[u8; 32]> {
    ensure!(
        text.len() == 64 && text.is_ascii(),
        "{what} must be 64 ASCII hex characters"
    );
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)
            .with_context(|| format!("{what} is not hex"))?;
    }
    Ok(out)
}

pub fn run(runtime: &Runtime, args: ReleaseArgs) -> Result<Value> {
    ensure!(args.db.is_absolute(), "database path must be absolute");
    for root in &args.root {
        ensure!(root.is_absolute(), "root must be absolute");
    }
    ensure!(
        args.recover_owner.is_some() || args.release,
        "nothing to do: pass --recover-owner <uuid> and/or --release"
    );
    // Validate all explicit operation selectors before any host/schema/recovery IO.
    let selected_digest = if args.release {
        Some(parse32(
            args.digest.as_deref().context("--release needs --digest")?,
            "digest",
        )?)
    } else {
        None
    };
    if let Some(text) = args.fingerprint.as_deref() {
        parse32(text, "fingerprint")?;
    }
    let discard = args.discard_empty_stage || args.discard_stage;
    let received = args.discard_received_stage || args.confirm_disposal_absence;
    ensure!(
        !(discard && received),
        "received and pre-DATA discard modes cannot mix"
    );
    ensure!(
        !(args.discard_empty_stage && args.discard_stage),
        "discard modes are mutually exclusive"
    );
    let content = match (
        args.discard_stage || received,
        args.expected_bytes,
        args.expected_sha256.as_deref(),
    ) {
        (false, None, None) => None,
        (true, Some(bytes), Some(sha)) if bytes <= 1u64 << 30 && (received || bytes > 0) => {
            Some((bytes, parse32(sha, "stage SHA-256")?))
        }
        _ => anyhow::bail!(
            "content discard needs --discard-stage and exact bytes (1..=1GiB)/SHA-256"
        ),
    };
    #[cfg(not(windows))]
    let _ = content;
    if discard || received {
        ensure!(cfg!(windows), "stage discard is supported only on Windows");
        ensure!(
            args.release
                && args.recover_owner.is_some()
                && selected_digest.is_some()
                && args.expected_revision.is_some_and(|v| v > 0)
                && args
                    .expected_file_id
                    .as_ref()
                    .is_some_and(|s| !s.is_empty() && s.len() <= 64)
                && args.fingerprint.is_none(),
            "discard needs release, stopped owner, digest and exact revision/file ID"
        );
    } else {
        ensure!(
            args.expected_revision.is_none() && args.expected_file_id.is_none(),
            "discard selectors need an explicit discard mode"
        );
    }
    ensure!(
        args.disposal_intent.is_none() || received,
        "disposal intent selector needs received disposal mode"
    );
    ensure!(
        !args.confirm_disposal_absence || args.disposal_intent.is_some(),
        "absence confirmation requires persisted intent ID"
    );
    if received {
        #[cfg(not(windows))]
        anyhow::bail!("received disposal requires Windows original-object primitives");
        #[cfg(windows)]
        {
            let (bytes, sha256) = content.context("received disposal content approval missing")?;
            let approval = super::discard_received::ReceivedDisposalApproval {
                stopped_owner: args.recover_owner.context("stopped owner missing")?,
                expected_revision: args.expected_revision.context("revision missing")?,
                file_id: args.expected_file_id.clone().context("file ID missing")?,
                bytes,
                sha256,
                intent: args.disposal_intent,
                confirm_absent: args.confirm_disposal_absence,
            };
            approval.validate()?;
            let host =
                runtime.open_fleet_host(&args.db, super::inventory::InventoryLimits::default())?;
            let digest = selected_digest.context("received disposal digest missing")?;
            let row = host
                .obligations()?
                .into_iter()
                .find(|s| s.job().digest().is_ok_and(|d| d == digest))
                .context("no obligation with that digest")?;
            let declared = crate::config::Policy::new(args.root.clone(), false)?;
            declared.resolve(&row.job().destination_path)?;
            let path = row.stage().context("no live disposal stage")?.path();
            declared.resolve(path.to_str().context("stage path must be UTF8")?)?;
            let finished = host.dispose_received_stage(&JobKey::from_job(row.job()), approval)?;
            let out = json!({"authority":false,"disposal":finished.disposal(),
                "phase":format!("{:?}",finished.phase()),"received":finished.received(),
                "hasReceipt":finished.receipt().is_some(),"remoteCleanupConfirmed":false,
                "physicalBytesReclaimed":null});
            return final_report(host, out);
        }
    }
    let host = runtime.open_fleet_host(&args.db, super::inventory::InventoryLimits::default())?;
    if discard {
        let stopped = args
            .recover_owner
            .context("discard stopped owner missing")?;
        let rows = host.obligations()?;
        let selected = rows
            .iter()
            .find(|r| r.job().digest().is_ok_and(|d| Some(d) == selected_digest))
            .context("no obligation with that digest")?;
        ensure!(
            selected.owner() == stopped
                && Some(selected.revision()) == args.expected_revision
                && selected.is_absence_candidate()
                && !selected.job().overwrite
                && selected.stage().and_then(|s| s.allocation()).is_some_and(
                    |a| !a.is_anonymous() && a.file_id() == args.expected_file_id.as_deref()
                ),
            "discard owner/revision/state/file identity selection changed"
        );
        ensure!(
            rows.iter().filter(|r| r.owner() == stopped).count() == 1,
            "discard requires a sole selected stopped-owner row; bulk recovery is not approved"
        );
        let declared = crate::config::Policy::new(args.root.clone(), false)?;
        declared.resolve(&selected.job().destination_path)?;
        declared.resolve(
            selected
                .stage()
                .context("discard stage missing")?
                .path()
                .to_str()
                .context("stage path must be UTF-8")?,
        )?;
    }
    let mut out = json!({"authority": false});
    if let Some(stopped) = args.recover_owner {
        let rows = host.recover_stopped_owner(stopped)?;
        out["recovered"] = json!(
            rows.iter()
                .map(|r| json!({
                    "digest": hex(&r.job().digest().unwrap_or_default()),
                    "phase": format!("{:?}", r.phase()),
                    "owner": r.owner().to_string(),
                    "revision": r.revision(),
                }))
                .collect::<Vec<_>>()
        );
    }
    if args.release {
        let digest = selected_digest.context("--release needs --digest")?;
        let row = host
            .obligations()?
            .into_iter()
            .find(|r| r.job().digest().is_ok_and(|d| d == digest))
            .context("no obligation with that digest")?;
        let key = JobKey::from_job(row.job());
        // The approval MUST bind this process's own fresh observation: the
        // fingerprint includes the owning fence instance, so it is stale as soon as
        // the owner changes. Naming the digest plus an explicit --release is the
        // operator's decision; eligibility is then re-proved here.
        #[cfg(windows)]
        if discard {
            let observed = host.inspect_empty_discard(&key)?;
            let approval = match content {
                None => super::discard_empty::EmptyStageApproval::approve_observed(
                    observed.fingerprint(),
                ),
                Some((bytes, sha)) => super::discard_empty::EmptyStageApproval::approve_content(
                    observed.fingerprint(),
                    bytes,
                    sha,
                )?,
            };
            let released = host.discard_empty_stage(&key, row.revision(), approval)?;
            if let Some((bytes, sha)) = content {
                out["discardedStage"] = json!({"originalFileId":args.expected_file_id,
                    "method":"windowsOriginalHandleDisposition","observedBytes":bytes,
                    "observedSha256":hex(&sha),"physicalBytesReclaimed":null,
                    "observationScope":"localReadSequence","notDurabilityProof":true,
                    "dataReceipt":false});
            } else {
                out["discardedEmptyStage"] = json!({"originalFileId":args.expected_file_id,
                    "method":"windowsOriginalHandleDisposition","physicalBytesReclaimed":0,
                    "notDurabilityProof":true});
            }
            out["released"] = json!({"digest":hex(&digest),"phase":format!("{:?}",released.phase()),
                "revision":released.revision(),"stagePresent":released.stage().is_some()});
            return final_report(host, out);
        }
        let report = host.inspect_allocation(&key)?;
        ensure!(
            report.eligible_for_absence_release(),
            "allocation is not eligible for absence release (state {:?}, databaseMatches {}, originStopped {})",
            report.state(),
            report.database_matches(),
            report.origin_stopped()
        );
        if let Some(expected) = args.fingerprint.as_deref() {
            ensure!(
                report.fingerprint() == parse32(expected, "fingerprint")?,
                "fingerprint does not match this process's fresh observation"
            );
        }
        let released = host.release_absent_allocation(
            &key,
            row.revision(),
            AbsenceApproval::approve_expected_fingerprint(report.fingerprint()),
        )?;
        out["released"] = json!({
            "digest": hex(&digest),
            "phase": format!("{:?}", released.phase()),
            "revision": released.revision(),
            "stagePresent": released.stage().is_some(),
        });
    }
    final_report(host, out)
}

fn final_report(host: super::host::FleetHost<'_>, mut out: Value) -> Result<Value> {
    let report = host.inventory()?;
    let (bytes, slots) = report.recorded_usage();
    out["recordedBytes"] = json!(bytes);
    out["recordedSlots"] = json!(slots);
    out["complete"] = json!(report.complete());
    host.close()?;
    Ok(out)
}
