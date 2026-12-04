//! Descriptive batching against one observed, initialized target journal.
use super::{
    directory_apply::eligible,
    directory_plan::{self, ReviewPlan},
    directory_scope::DirectoryNamespace,
    fence::local_path,
    inventory::{self, InventoryLimits},
    job::MAX_JOBS,
    journal::Journal,
    manifest::{Comparison, Difference, diff},
};
use crate::config::Policy;
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub(crate) struct CapacityArgs {
    #[arg(long)]
    pub source_observation: PathBuf,
    #[arg(long)]
    pub target_observation: PathBuf,
    #[arg(long)]
    pub constraints: PathBuf,
    #[arg(long)]
    pub namespace: PathBuf,
    #[arg(long)]
    pub partition: String,
    #[arg(long)]
    pub db: PathBuf,
    #[arg(long, default_value_t = 32)]
    pub batch_files: usize,
}

impl CapacityArgs {
    pub(crate) fn review(&self) -> Result<ReviewPlan> {
        ensure!(
            (1..=MAX_JOBS).contains(&self.batch_files),
            "invalid capacity batch size"
        );
        for p in [
            &self.source_observation,
            &self.target_observation,
            &self.constraints,
        ] {
            local_path(p)?;
        }
        let review = directory_plan::from_files(
            &self.source_observation,
            &self.target_observation,
            &self.constraints,
        )?;
        eligible(&review)?;
        Ok(review)
    }
}

// Caller holds the actual Runtime's registry and filesystem gate. All journal
// rows (not only live reservations or receipts) consume the persistent cap.
pub(crate) struct CapacityObservation {
    pub(crate) rows: usize,
    pub(crate) object_ids: [String; 3],
}

pub(crate) fn observe(
    policy: &Policy,
    args: &CapacityArgs,
    review: &ReviewPlan,
) -> Result<CapacityObservation> {
    ensure!(
        policy.allow_transfers,
        "directory capacity observation disabled"
    );
    let target_root = &review.constraints.target.root;
    let root = Path::new(target_root);
    local_path(root)?;
    local_path(&args.db)?;
    let state = args
        .db
        .parent()
        .and_then(Path::to_str)
        .context("capacity database needs an absolute UTF-8 parent")?;
    let data_root = policy.resolve(target_root)?;
    let db_root = policy.resolve(state)?;
    ensure!(
        policy.roots.len() == 2
            && data_root != db_root
            && policy.roots.contains(&data_root)
            && policy.roots.contains(&db_root),
        "capacity policy requires exactly its target and database directories"
    );
    let ns = DirectoryNamespace::open(&args.namespace)?;
    let scope = ns.check_partition(&args.partition, root, &args.db)?;
    let mut db = scope.open_observation_connection()?;
    let rows = Journal::inventory_rows(&mut db.connection, &db.fence)
        .context("capacity requires an initialized, valid target journal")?;
    for row in &rows {
        scope.check_destination(policy, &row.job().destination_path)?;
    }
    let inv = inventory::inspect(
        policy,
        &policy.roots,
        &rows,
        &db.fence,
        InventoryLimits::default(),
    )?;
    ensure!(
        inv.complete() && inv.recorded_usage() == (0, 0),
        "unresolved inventory or debt blocks capacity planning"
    );
    db.fence.check_connection(&db.connection)?;
    scope.verify()?;
    Ok(CapacityObservation {
        rows: rows.len(),
        object_ids: scope.object_ids(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Batch {
    first_file_index: usize,
    paths: Vec<String>,
    bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CapacityPlan {
    version: u8,
    kind: &'static str,
    plan_id: String,
    partition: String,
    status: &'static str,
    authorization: bool,
    reservation: bool,
    apply_supported: bool,
    target_root: String,
    observed_rows: usize,
    row_limit: usize,
    remaining_slots: usize,
    selected_files: usize,
    selected_bytes: u64,
    planned_directories: usize,
    batch_file_limit: usize,
    batches: Vec<Batch>,
}

impl CapacityPlan {
    pub(super) fn shortfall(&self) -> usize {
        self.selected_files.saturating_sub(self.remaining_slots)
    }

    pub(super) fn suppress_batches(&mut self) {
        self.batches.clear();
    }
}

pub(crate) fn build(
    review: &ReviewPlan,
    partition: &str,
    used: usize,
    batch_files: usize,
) -> Result<CapacityPlan> {
    ensure!(
        used <= MAX_JOBS && (1..=MAX_JOBS).contains(&batch_files),
        "invalid directory capacity bounds"
    );
    let plan = diff(
        &review.source.manifest,
        &review.target.manifest,
        Comparison::Checksum,
    )?;
    let mut files = Vec::new();
    let mut planned_directories = 0;
    for change in plan.changes() {
        match change.difference {
            Difference::CopyWholeFile { bytes, .. } => files.push((&change.path, bytes)),
            Difference::EnsureDirectory => planned_directories += 1,
            _ => anyhow::bail!("blocked directory plan cannot be batched"),
        }
    }
    let remaining_slots = MAX_JOBS - used;
    let fits = files.len() <= remaining_slots;
    let batches = if fits {
        files
            .chunks(batch_files)
            .enumerate()
            .map(|(i, b)| Batch {
                first_file_index: i * batch_files,
                paths: b.iter().map(|(path, _)| (*path).clone()).collect(),
                bytes: b.iter().map(|(_, bytes)| *bytes).sum(),
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(CapacityPlan {
        version: 1,
        kind: "directoryCapacityPlan",
        plan_id: review.id().into(),
        partition: partition.into(),
        status: if fits {
            "fitsObservedCapacity"
        } else {
            "exceedsObservedCapacity"
        },
        authorization: false,
        reservation: false,
        apply_supported: false,
        target_root: review.constraints.target.root.clone(),
        observed_rows: used,
        row_limit: MAX_JOBS,
        remaining_slots,
        selected_files: files.len(),
        selected_bytes: plan.file_bytes_selected(),
        planned_directories,
        batch_file_limit: batch_files,
        batches,
    })
}

#[cfg(test)]
#[path = "directory_capacity_plan_tests.rs"]
mod tests;
