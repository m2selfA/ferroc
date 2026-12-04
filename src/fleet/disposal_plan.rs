//! Local diagnostic disposal options. No owner recovery, schema initialization,
//! file deletion, receipt mutation or reusable approval is produced here.
use super::{
    fence::OwnerFence,
    inventory::{self, InventoryLimits},
    journal::{Journal, Snapshot},
    reconcile::{self, ObjectState, Reconciliation},
};
use crate::config::Policy;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn next_step(row: &Snapshot, observation: Option<&Reconciliation>) -> &'static str {
    if let Some(intent) = row.disposal() {
        return if intent.completed() {
            "preserveDisposalHistory"
        } else if cfg!(windows) {
            "explicitDisposalContinuationRequired"
        } else {
            "preserveDisposalIntentUnsupportedPlatform"
        };
    }
    if row.receipt().is_some() {
        return "preserveReceiptHistory";
    }
    if row.stage().is_none() {
        return "noLiveAllocation";
    }
    if row.intent().is_some() || row.receipt().is_some() {
        return "preserveCommitOrReceipt";
    }
    let Some(view) = observation else {
        return "inspectUnresolvedState";
    };
    if !view.database_matches() || !view.origin_stopped() {
        return "inspectUnresolvedState";
    }
    match view.state() {
        ObjectState::AnonymousUnobservable => "anonymousDebtCannotBeReleasedByAbsence",
        ObjectState::Absent if row.is_absence_candidate() => {
            "recoverThenReinspectForAbsenceRelease"
        }
        ObjectState::Absent => "receiveStateDoesNotSupportAbsenceRelease",
        ObjectState::PresentBoundIdsMatch => "preserveNamedStage",
        ObjectState::PresentUnbound => "unboundObjectMustBePreserved",
        _ => "unsafeObservationMustBePreserved",
    }
}

/// Caller holds this Runtime's registry then real filesystem gate. The only
/// SQLite connection is query-only/zero-busy on the existing fenced object.
/// The normal native fence may create its persistent empty lock sidecar; that
/// is not journal initialization, owner recovery or durable process-stop proof.
pub(crate) fn observe(policy: &Policy, path: &Path, roots: &[PathBuf]) -> Result<Value> {
    ensure!(path.is_absolute(), "database path must be absolute");
    ensure!(
        !roots.is_empty() && roots.len() <= InventoryLimits::default().max_directories,
        "disposal root scope is empty or exceeds inventory bounds"
    );
    for root in roots {
        ensure!(root.is_absolute(), "root must be absolute");
    }
    let declared = Policy::new(roots.to_vec(), false)?;
    let database = policy.resolve(path.to_str().context("database path must be UTF-8")?)?;
    ensure!(
        database == std::fs::canonicalize(path)?,
        "database policy mismatch"
    );
    // Acquisition checks the ORIGINAL path, so a final symlink cannot be hidden
    // by the canonical path used for the policy comparison above.
    let fence = OwnerFence::acquire(path)?;
    let mut db = fence.open_observation_connection()?;
    let rows = Journal::inventory_rows(&mut db.connection, &db.fence)?;
    // Both the Runtime policy and explicit --root scope constrain every row.
    for row in &rows {
        policy.resolve(&row.job().destination_path)?;
        declared.resolve(&row.job().destination_path)?;
        if let Some(stage) = row.stage() {
            let path = stage.path().to_str().context("stage path must be UTF-8")?;
            policy.resolve(path)?;
            declared.resolve(path)?;
        }
    }
    let inventory =
        inventory::inspect(policy, roots, &rows, &db.fence, InventoryLimits::default())?;
    let mut entries = Vec::with_capacity(rows.len());
    for row in &rows {
        let observed = if row.stage().is_some() {
            Some(reconcile::observe(row, &db.fence, policy)?.0)
        } else {
            None
        };
        let next = next_step(row, observed.as_ref());
        entries.push(json!({
            "digest": hex(&row.job().digest()?),
            "owner": row.owner(),
            "revision": row.revision(),
            "phase": format!("{:?}", row.phase()),
            "reservedBytes": row.stage().map_or(0, |s| s.reserved_bytes()),
            "reservedSlots": usize::from(row.stage().is_some()),
            "recordedFileId": row.stage().and_then(|s| s.allocation()).and_then(|a| a.file_id()),
            "disposal": row.disposal(),
            "hasReceipt": row.receipt().is_some(),
            "hasCommitIntent": row.intent().is_some(),
            "stagePath": row.stage().map(|s| s.path().display().to_string()),
            "objectState": observed.as_ref().map(|v| format!("{:?}", v.state())),
            "databaseMatches": observed.as_ref().map(Reconciliation::database_matches),
            "originStoppedUnderFence": observed.as_ref().map(Reconciliation::origin_stopped),
            "ownerRecovered": observed.as_ref().map(Reconciliation::owner_recovered),
            "nextStep": next,
            "canRequestAbsenceRelease": next == "recoverThenReinspectForAbsenceRelease",
            "releaseRequiresFreshObservation": true,
            "deleteSupported": false,
        }));
    }
    db.fence.check_connection(&db.connection)?;
    let (bytes, slots) = inventory.recorded_usage();
    Ok(json!({
        "version": 1,
        "authority": false,
        "observationScope": "localDisposalReadSequence",
        "localMaintenanceCapabilities": {
            "platform": std::env::consts::OS,
            "absenceRelease": true,
            "originalHandleDisposal": cfg!(windows),
            "receivedDisposalContinuation": cfg!(windows),
            "anonymousAbsenceRelease": false,
            "disposalUnavailableReason": if cfg!(windows) { None } else { Some("noQualifiedOriginalObjectDeletion") },
            "requiresExplicitApprovalAndFreshChecks": true,
        },
        "snapshot": false,
        "ownerRecoveryPerformed": false,
        "releasePerformed": false,
        "deleteSupported": false,
        "databaseReadOnly": true,
        "fenceSidecarMayBeCreated": true,
        "recordedBytes": bytes,
        "recordedSlots": slots,
        "inventoryComplete": inventory.complete(),
        "findingsTruncated": inventory.findings_truncated(),
        "findings": inventory.findings().iter().map(|f| json!({"kind":format!("{:?}",f.kind),"path":f.path})).collect::<Vec<_>>(),
        "entries": entries,
    }))
}

#[cfg(test)]
#[path = "disposal_plan_tests.rs"]
mod tests;
