//! Offline review of explicitly assigned partitions in one managed namespace.
use super::{
    directory_capacity::{self as capacity, CapacityArgs, CapacityPlan},
    directory_scope::DirectoryNamespace,
    fence::local_path,
    job::MAX_JOBS,
    setup_config::read_bounded,
};
use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

pub(super) const MAX_PARTITIONS: usize = 16;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    pub(super) version: u8,
    pub(super) namespace: PathBuf,
    pub(super) partitions: Vec<Partition>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Partition {
    pub(super) name: String,
    pub(super) source_observation: PathBuf,
    pub(super) target_observation: PathBuf,
    pub(super) constraints: PathBuf,
    #[serde(default = "default_batch_files")]
    pub(super) batch_files: usize,
}

fn default_batch_files() -> usize {
    32
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CapacitySet {
    version: u8,
    kind: &'static str,
    status: &'static str,
    authorization: bool,
    reservation: bool,
    apply_supported: bool,
    observation_scope: &'static str,
    partitions: Vec<CapacityPlan>,
    shortfalls: Vec<Shortfall>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shortfall {
    partition: String,
    missing_slots: usize,
}

pub(super) fn from_file(runtime: &Runtime, path: &Path) -> Result<CapacitySet> {
    local_path(path)?;
    let request: Request = serde_json::from_slice(&read_bounded(path)?)
        .context("invalid directory capacity set request")?;
    plan(runtime, request)
}

fn plan(runtime: &Runtime, request: Request) -> Result<CapacitySet> {
    ensure!(
        request.version == 1 && (1..=MAX_PARTITIONS).contains(&request.partitions.len()),
        "invalid capacity set version or partition count"
    );
    let ns = DirectoryNamespace::open(&request.namespace)?;
    let mut names = BTreeSet::new();
    let mut expected_roots = Vec::<PathBuf>::new();
    let mut entries = Vec::new();
    for partition in request.partitions {
        ensure!(
            names.insert(partition.name.clone()),
            "duplicate capacity set partition"
        );
        ensure!(
            (1..=MAX_JOBS).contains(&partition.batch_files),
            "invalid capacity batch size"
        );
        let (target, db) = ns.partition_paths(&partition.name)?;
        let state = db
            .parent()
            .context("capacity set database parent missing")?
            .to_owned();
        for root in [&target, &state] {
            let resolved = runtime
                .policy
                .resolve(root.to_str().context("non-UTF8 capacity set root")?)?;
            ensure!(
                resolved == *root,
                "capacity set root does not resolve to its assignment"
            );
            ensure!(
                !expected_roots
                    .iter()
                    .any(|other| root.starts_with(other) || other.starts_with(root)),
                "capacity set roots overlap"
            );
            expected_roots.push(root.clone());
        }
        entries.push((
            CapacityArgs {
                source_observation: partition.source_observation,
                target_observation: partition.target_observation,
                constraints: partition.constraints,
                namespace: request.namespace.clone(),
                partition: partition.name,
                db,
                batch_files: partition.batch_files,
            },
            [target, state],
        ));
    }
    ensure!(
        runtime.policy.roots.len() == expected_roots.len()
            && expected_roots
                .iter()
                .all(|p| runtime.policy.roots.contains(p)),
        "capacity set policy must allow exactly its assigned roots"
    );

    let mut plans = Vec::new();
    let mut objects = BTreeSet::new();
    let mut device = None;
    for (args, roots) in entries {
        // Drop the imported review and release the database fence between partitions.
        let review = args
            .review()
            .with_context(|| format!("capacity review for {}", args.partition))?;
        let target = &review.constraints.target;
        ensure!(
            runtime.policy.resolve(&target.root)? == roots[0],
            "capacity set review targets a different partition"
        );
        let device = device.get_or_insert_with(|| target.device_id.clone());
        ensure!(
            *device == target.device_id,
            "capacity set mixes target devices"
        );
        let used = runtime
            .observe_directory_capacity(&roots, &args, &review)
            .with_context(|| format!("capacity observation for {}", args.partition))?;
        ensure!(
            used.object_ids.into_iter().all(|id| objects.insert(id)),
            "capacity set reuses a native root or database object"
        );
        let result = capacity::build(&review, &args.partition, used.rows, args.batch_files)?;
        plans.push((args.partition, result));
    }
    Ok(summarize(plans))
}

pub(super) fn summarize(mut named: Vec<(String, CapacityPlan)>) -> CapacitySet {
    let shortfalls: Vec<_> = named
        .iter()
        .filter_map(|(name, plan)| {
            let missing_slots = plan.shortfall();
            (missing_slots > 0).then(|| Shortfall {
                partition: name.clone(),
                missing_slots,
            })
        })
        .collect();
    if !shortfalls.is_empty() {
        for (_, plan) in &mut named {
            plan.suppress_batches();
        }
    }
    CapacitySet {
        version: 1,
        kind: "directoryCapacitySet",
        status: if shortfalls.is_empty() {
            "fitsObservedCapacity"
        } else {
            "exceedsObservedCapacity"
        },
        authorization: false,
        reservation: false,
        apply_supported: false,
        observation_scope: "sequentialLocalPartitionReads",
        partitions: named.into_iter().map(|(_, plan)| plan).collect(),
        shortfalls,
    }
}

#[cfg(test)]
#[path = "directory_capacity_set_tests.rs"]
mod tests;
