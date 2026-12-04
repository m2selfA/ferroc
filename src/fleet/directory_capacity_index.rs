//! Validates archived group correspondence without opening a namespace or journal.
use super::{
    directory_apply::eligible,
    directory_capacity,
    directory_capacity_set::{self as capacity_set, MAX_PARTITIONS},
    directory_observation::{MAX_IMPORT, read_observation},
    directory_plan,
    directory_scope::scope_name,
    fence::local_path,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, digest::Output};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_GROUPS: usize = 64;
const MAX_TOTAL_PARTITIONS: usize = MAX_GROUPS * MAX_PARTITIONS;
const MAX_ARTIFACT_BYTES: usize = 512 * 1024 * 1024;
const MAX_REQUEST_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    version: u8,
    namespace: PathBuf,
    expected_partitions: Vec<String>,
    groups: Vec<GroupInput>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GroupInput {
    request: PathBuf,
    request_sha256: String,
    report: PathBuf,
    report_sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReportRows {
    partitions: Vec<ObservedRows>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ObservedRows {
    observed_rows: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Index {
    version: u8,
    kind: &'static str,
    observation_scope: &'static str,
    authorization: bool,
    reservation: bool,
    apply_supported: bool,
    namespace: PathBuf,
    target_device_id: String,
    index_request_sha256: String,
    partitions: usize,
    groups: Vec<Group>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    request_sha256: String,
    report_sha256: String,
    members: Vec<Member>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    partition: String,
    plan_id: String,
    source_observation_sha256: String,
    target_observation_sha256: String,
    constraints_sha256: String,
    observed_rows: usize,
    missing_slots: usize,
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_artifact(path: &Path, max: usize, budget: &mut usize) -> Result<Vec<u8>> {
    local_path(path)?;
    let meta = fs::symlink_metadata(path).context("capacity index artifact unavailable")?;
    ensure!(
        meta.is_file(),
        "capacity index artifact must be a regular file"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "capacity index artifact must not be a reparse point"
        );
    }
    let limit = (*budget).min(max);
    ensure!(
        meta.len() <= limit as u64,
        "capacity index artifact byte limit exceeded"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= limit,
        "capacity index artifact byte limit exceeded"
    );
    *budget -= bytes.len();
    Ok(bytes)
}

pub(super) fn from_file(path: &Path) -> Result<Index> {
    let mut budget = MAX_ARTIFACT_BYTES;
    let raw = read_artifact(path, MAX_REQUEST_BYTES, &mut budget)?;
    let request: Request =
        serde_json::from_slice(&raw).context("invalid capacity index request")?;
    local_path(&request.namespace)?;
    ensure!(
        request.version == 1
            && (1..=MAX_GROUPS).contains(&request.groups.len())
            && (1..=MAX_TOTAL_PARTITIONS).contains(&request.expected_partitions.len()),
        "invalid capacity index version or size"
    );
    let mut missing = BTreeSet::new();
    for name in &request.expected_partitions {
        scope_name(name)?;
        ensure!(
            missing.insert(name.as_str()),
            "duplicate expected capacity partition"
        );
    }
    let mut groups = Vec::new();
    let mut device = None;
    for (index, input) in request.groups.into_iter().enumerate() {
        groups.push(
            check_group(
                input,
                &request.namespace,
                &mut missing,
                &mut device,
                &mut budget,
            )
            .with_context(|| format!("capacity index group {}", index + 1))?,
        );
    }
    ensure!(missing.is_empty(), "missing expected capacity partition");
    Ok(Index {
        version: 1,
        kind: "directoryCapacityIndex",
        observation_scope: "archivedCapacitySetReports",
        authorization: false,
        reservation: false,
        apply_supported: false,
        namespace: request.namespace,
        target_device_id: device.context("missing target device label")?,
        index_request_sha256: sha(&raw),
        partitions: request.expected_partitions.len(),
        groups,
    })
}

fn check_group(
    input: GroupInput,
    namespace: &Path,
    missing: &mut BTreeSet<&str>,
    device: &mut Option<String>,
    budget: &mut usize,
) -> Result<Group> {
    let request = read_artifact(&input.request, MAX_REQUEST_BYTES, budget)?;
    ensure!(
        sha(&request) == input.request_sha256,
        "capacity group request SHA-256 mismatch"
    );
    let request: capacity_set::Request = serde_json::from_slice(&request)?;
    ensure!(
        request.version == 1
            && request.namespace == namespace
            && (1..=MAX_PARTITIONS).contains(&request.partitions.len()),
        "capacity group namespace, version or size mismatch"
    );
    for part in &request.partitions {
        ensure!(
            missing.remove(part.name.as_str()),
            "unexpected or repeated capacity partition"
        );
    }
    let report = read_artifact(&input.report, MAX_IMPORT, budget)?;
    ensure!(
        sha(&report) == input.report_sha256,
        "capacity group report SHA-256 mismatch"
    );
    let rows: ReportRows = serde_json::from_slice(&report)?;
    ensure!(
        rows.partitions.len() == request.partitions.len(),
        "capacity group report member count mismatch"
    );

    let mut members = Vec::new();
    let mut plans = Vec::new();
    for (part, row) in request.partitions.into_iter().zip(rows.partitions) {
        let constraints_raw = read_artifact(&part.constraints, 16 * 1024, budget)?;
        let constraints_sha256 = sha(&constraints_raw);
        let constraints: directory_plan::PlanConstraints =
            serde_json::from_slice(&constraints_raw)?;
        ensure!(
            Path::new(&constraints.target.root) == namespace.join("data").join(&part.name),
            "capacity group target root does not match its partition"
        );
        let expected = device.get_or_insert_with(|| constraints.target.device_id.clone());
        ensure!(
            expected == &constraints.target.device_id,
            "capacity index mixes target devices"
        );
        let source = read_observation(
            read_artifact(&part.source_observation, MAX_IMPORT, budget)?.as_slice(),
        )?;
        let target = read_observation(
            read_artifact(&part.target_observation, MAX_IMPORT, budget)?.as_slice(),
        )?;
        let source_observation_sha256 =
            format!("{:x}", Output::<Sha256>::from(source.stream_digest));
        let target_observation_sha256 =
            format!("{:x}", Output::<Sha256>::from(target.stream_digest));
        let review = directory_plan::build(source, target, constraints)?;
        eligible(&review)?;
        let plan =
            directory_capacity::build(&review, &part.name, row.observed_rows, part.batch_files)?;
        members.push(Member {
            partition: part.name.clone(),
            plan_id: review.id().into(),
            source_observation_sha256,
            target_observation_sha256,
            constraints_sha256,
            observed_rows: row.observed_rows,
            missing_slots: plan.shortfall(),
        });
        plans.push((part.name, plan));
    }
    // Rebuild all fields derived from the input files and the reported counts.
    // Exact encoding also rejects unknown fields, duplicate keys and reordering.
    let mut canonical = serde_json::to_vec(&capacity_set::summarize(plans))?;
    canonical.push(b'\n');
    ensure!(
        canonical == report,
        "capacity group report differs from its reconstructed plan"
    );
    Ok(Group {
        request_sha256: input.request_sha256,
        report_sha256: input.report_sha256,
        members,
    })
}

#[cfg(test)]
#[path = "directory_capacity_index_tests.rs"]
mod tests;
