//! Review-only plans from two complete observations. No IO/write capability.
use super::{
    directory_observation::{ImportedObservation, read_observation},
    manifest::{Comparison, CopyTarget, Difference, diff},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{BufReader, Read},
    path::Path,
};
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EndpointExpectation {
    pub device_id: String,
    pub alias: String,
    pub root: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanConstraints {
    pub version: u16,
    pub source: EndpointExpectation,
    pub target: EndpointExpectation,
    #[serde(default)]
    pub quick: bool,
    #[serde(default)]
    pub allow_replace: bool,
    pub max_selected_files: usize,
    pub max_selected_bytes: u64,
}
impl PlanConstraints {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1
                && (1..=100000).contains(&self.max_selected_files)
                && self.max_selected_bytes <= super::protocol::MAX_FILE_BYTES,
            "invalid plan constraints"
        );
        for e in [&self.source, &self.target] {
            ensure!(
                !e.device_id.is_empty()
                    && e.device_id.len() <= 128
                    && !e.alias.is_empty()
                    && e.alias.len() <= 64
                    && !e.root.is_empty()
                    && e.root.len() <= 4096,
                "invalid endpoint expectation"
            );
        }
        ensure!(
            self.source.device_id != self.target.device_id || self.source.root != self.target.root,
            "source and target identify same root"
        );
        Ok(())
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPlan {
    plan_id: String,
    pub(super) details: Value,
    #[serde(skip)]
    pub(super) source: ImportedObservation,
    #[serde(skip)]
    pub(super) target: ImportedObservation,
    #[serde(skip)]
    pub(super) constraints: PlanConstraints,
}
impl ReviewPlan {
    pub fn id(&self) -> &str {
        &self.plan_id
    }
}
/// Source/target descriptor labels are caller assertions at this import boundary.
/// This function cannot establish peer authority from JSON or reconstruct live IO.
pub fn build(
    source: ImportedObservation,
    target: ImportedObservation,
    constraints: PlanConstraints,
) -> Result<ReviewPlan> {
    constraints.validate()?;
    for (o, e) in [
        (&source, &constraints.source),
        (&target, &constraints.target),
    ] {
        ensure!(
            o.descriptor.device_id == e.device_id
                && o.descriptor.alias == e.alias
                && o.descriptor.root == e.root,
            "observation endpoint differs from explicit expectation"
        );
    }
    let comparison = if constraints.quick {
        Comparison::Quick
    } else {
        Comparison::Checksum
    };
    let plan = diff(&source.manifest, &target.manifest, comparison)?;
    let source_map: std::collections::BTreeMap<_, _> = source.manifest.entries().collect();
    let target_map: std::collections::BTreeMap<_, _> = target.manifest.entries().collect();
    let mut files = 0usize;
    let mut blocked = false;
    let mut preconditions = Vec::new();
    for item in plan.changes() {
        match &item.difference {
            Difference::CopyWholeFile { target, .. } => {
                files += 1;
                if *target == CopyTarget::ExistingFile && !constraints.allow_replace {
                    blocked = true;
                }
            }
            Difference::TypeConflict { .. } | Difference::BlockedByAncestor { .. } => {
                blocked = true
            }
            _ => {}
        }
        preconditions.push(json!({"path":item.path,"observedSource":source_map.get(item.path.as_str()),"observedTarget":target_map.get(item.path.as_str()),"mustReobserveBeforeApply":true}));
    }
    ensure!(
        files <= constraints.max_selected_files
            && plan.file_bytes_selected() <= constraints.max_selected_bytes,
        "directory plan exceeds selected file/byte budget"
    );
    let details = json!({"version":1,"kind":"directoryReviewPlan","authorization":false,"lease":false,"snapshot":false,"dryRun":true,"applySupported":false,"deleteSupported":false,"observationOrigin":"callerImportedEndpointMetadata","consistency":"readSequence","namespace":"exactUtf8Unqualified","comparison":comparison,"quickIsHeuristic":constraints.quick,"constraints":constraints,"source":{"descriptor":source.descriptor,"scanId":source.scan_id,"manifestDigest":source.manifest_digest,"importStreamDigest":source.stream_digest},"target":{"descriptor":target.descriptor,"scanId":target.scan_id,"manifestDigest":target.manifest_digest,"importStreamDigest":target.stream_digest},"diff":plan,"preconditions":preconditions,"selectedFiles":files,"blocked":blocked,"requiresNativeNameQualification":true,"requiresFreshBothLocalApprovals":true,"requiresCurrentFilesystemRevalidation":true,"retainedTargetsNeverDeleted":true});
    let bytes = serde_json::to_vec(&details)?;
    ensure!(
        bytes.len() <= super::directory_observation::MAX_IMPORT,
        "review plan exceeds output bound"
    );
    let mut digest = Sha256::new();
    digest.update(b"ferroc/directory-review-plan/v1\0");
    digest.update(bytes);
    Ok(ReviewPlan {
        plan_id: format!("plan-{:x}", digest.finalize()),
        details,
        source,
        target,
        constraints,
    })
}
pub fn from_files(source: &Path, target: &Path, constraints: &Path) -> Result<ReviewPlan> {
    let mut bytes = Vec::new();
    std::fs::File::open(constraints)?
        .take(16385)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 16384, "plan constraints exceed16KiB");
    let constraints: PlanConstraints =
        serde_json::from_slice(&bytes).context("invalid plan constraints JSON")?;
    constraints.validate()?;
    let s = read_observation(BufReader::new(std::fs::File::open(source)?))?;
    let t = read_observation(BufReader::new(std::fs::File::open(target)?))?;
    build(s, t, constraints)
}
#[cfg(test)]
#[path = "directory_plan_tests.rs"]
pub(crate) mod tests;
