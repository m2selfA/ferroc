use super::*;
use crate::{
    fleet::{
        identity::{make_directory, new_private},
        job::{JobSpec, RoutePolicy},
        journal::JobKey,
        protocol::device_digest,
    },
    runtime::Runtime,
};
use clap::Parser;
use rusqlite::Connection;
use std::{io::Write, sync::Arc};
use uuid::Uuid;

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    db: PathBuf,
    policy: Policy,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("private");
        make_directory(&root).unwrap();
        let db = root.join("host.db");
        drop(new_private(&db).unwrap());
        let policy = Policy::new(vec![root.clone()], false).unwrap();
        Self {
            _temp: temp,
            root,
            db,
            policy,
        }
    }
    fn job(&self) -> JobSpec {
        JobSpec {
            version: crate::fleet::job::JOB_VERSION,
            fleet_id: Uuid::new_v4(),
            source_device: device_digest("source-A").unwrap(),
            target_device: device_digest("target-B").unwrap(),
            transfer_id: Uuid::new_v4(),
            file_id: Uuid::new_v4(),
            source_path: self.root.join("source.bin").to_str().unwrap().into(),
            destination_path: self.root.join("target.bin").to_str().unwrap().into(),
            bytes_total: 4096,
            sha256: [3; 32],
            overwrite: false,
            pre_image_sha256: None,
            route: RoutePolicy::RelayOnly,
            deadline_ms: 60_100,
            idempotency_key: "disposal-plan".into(),
        }
    }
    fn reserved(&self, create: bool, receiving: bool) -> (Uuid, Snapshot) {
        let f = OwnerFence::acquire(&self.db).unwrap();
        let mut db = f.open_connection().unwrap();
        let job = self.job();
        let key = JobKey::from_job(&job);
        let (_, s) = db.journal().unwrap().admit(job, 200).unwrap();
        let mut row = db
            .reserve_stage(
                &key,
                s.revision(),
                &self.policy,
                Arc::default(),
                InventoryLimits::default(),
            )
            .unwrap();
        if create {
            row = db
                .create_reserved_stage(&key, row.revision(), &self.policy, Arc::default())
                .unwrap();
        }
        if receiving {
            row = db
                .journal()
                .unwrap()
                .begin_receive(&key, row.revision())
                .unwrap();
        }
        (f.owner(), row)
    }
    fn plan(&self) -> Value {
        let mut p = self.policy.clone();
        p.allow_transfers = false;
        let rt = Runtime::new(p);
        rt.plan_fleet_disposal(&self.db, std::slice::from_ref(&self.root))
            .unwrap()
    }
}
fn snapshot(db: &Path) -> (String, Vec<(String, u64, String)>, Vec<i64>) {
    let c = Connection::open(db).unwrap();
    let mode = c
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    let rows = c
        .prepare("SELECT k,revision,body FROM ferroc_fleet_jobs_v1 ORDER BY k")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    let versions = c
        .prepare("SELECT version FROM ferroc_fleet_meta")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    (mode, rows, versions)
}
#[derive(Parser)]
struct ReleaseCli {
    #[command(flatten)]
    args: crate::fleet::release_cli::ReleaseArgs,
}
fn release(f: &Fixture, owner: Uuid, digest: &str) -> anyhow::Result<Value> {
    let cli = ReleaseCli::try_parse_from([
        "release",
        "--db",
        f.db.to_str().unwrap(),
        "--root",
        f.root.to_str().unwrap(),
        "--recover-owner",
        &owner.to_string(),
        "--release",
        "--digest",
        digest,
    ])
    .unwrap();
    let rt = Runtime::new(f.policy.clone());
    crate::fleet::release_cli::run(&rt, cli.args)
}

#[test]
fn platform_capabilities_never_grant_row_release_or_deletion() {
    let f = Fixture::new();
    let (_, row) = f.reserved(true, true);
    let before = snapshot(&f.db);
    let raw = std::fs::read(&f.db).unwrap();
    let p = f.plan();
    let c = &p["localMaintenanceCapabilities"];
    assert_eq!(c["platform"], std::env::consts::OS);
    assert_eq!(c["originalHandleDisposal"], cfg!(windows));
    assert_eq!(c["receivedDisposalContinuation"], cfg!(windows));
    assert_eq!(c["absenceRelease"], true);
    assert_eq!(c["anonymousAbsenceRelease"], false);
    assert_eq!(c["requiresExplicitApprovalAndFreshChecks"], true);
    assert_eq!(c["disposalUnavailableReason"].is_null(), cfg!(windows));
    assert_eq!(p["deleteSupported"], false);
    assert_eq!(p["authority"], false);
    assert_eq!(p["entries"][0]["canRequestAbsenceRelease"], false);
    assert_eq!(p["recordedBytes"], 4096);
    assert_eq!(p["recordedSlots"], 1);
    assert_eq!(snapshot(&f.db), before);
    assert_eq!(std::fs::read(&f.db).unwrap(), raw);
    assert!(row.stage().unwrap().path().exists());
}

#[test]
fn absent_reservation_plan_is_readonly_and_existing_explicit_release_settles() {
    let f = Fixture::new();
    let (owner, row) = f.reserved(false, false);
    let c = Connection::open(&f.db).unwrap();
    c.execute_batch("PRAGMA journal_mode=DELETE").unwrap();
    drop(c);
    let before = snapshot(&f.db);
    let bytes = std::fs::read(&f.db).unwrap();
    let plan = f.plan();
    assert_eq!(
        plan["entries"][0]["nextStep"],
        "recoverThenReinspectForAbsenceRelease"
    );
    assert_eq!(plan["entries"][0]["ownerRecovered"], false);
    assert_eq!(plan["entries"][0]["owner"], owner.to_string());
    assert_eq!(plan["entries"][0]["revision"], row.revision());
    assert_eq!(plan["recordedBytes"], 4096);
    assert_eq!(plan["recordedSlots"], 1);
    assert_eq!(plan["authority"], false);
    assert_eq!(snapshot(&f.db), before);
    assert_eq!(std::fs::read(&f.db).unwrap(), bytes);
    assert!(!PathBuf::from(format!("{}-wal", f.db.display())).exists());
    let settled = release(&f, owner, plan["entries"][0]["digest"].as_str().unwrap()).unwrap();
    assert_eq!(settled["recordedBytes"], 0);
    assert_eq!(settled["recordedSlots"], 0);
    assert_eq!(f.plan()["entries"][0]["nextStep"], "noLiveAllocation");
    assert!(release(&f, owner, plan["entries"][0]["digest"].as_str().unwrap()).is_err());
}
#[test]
fn stale_absent_plan_cannot_release_an_object_created_after_observation() {
    let f = Fixture::new();
    let (owner, row) = f.reserved(false, false);
    let plan = f.plan();
    let path = row.stage().unwrap().path();
    let mut file = new_private(path).unwrap();
    file.write_all(b"preserve").unwrap();
    drop(file);
    assert!(release(&f, owner, plan["entries"][0]["digest"].as_str().unwrap()).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"preserve");
    let current = f.plan();
    assert_eq!(current["recordedBytes"], 4096);
    assert_eq!(current["recordedSlots"], 1);
    assert_eq!(
        current["entries"][0]["nextStep"],
        "unboundObjectMustBePreserved"
    );
}
#[test]
fn bound_and_substituted_named_objects_never_produce_delete_or_release_permission() {
    let f = Fixture::new();
    let (_, row) = f.reserved(true, false);
    let path = row.stage().unwrap().path();
    let before = snapshot(&f.db);
    let first = f.plan();
    assert_eq!(first["entries"][0]["nextStep"], "preserveNamedStage");
    assert_eq!(first["entries"][0]["canRequestAbsenceRelease"], false);
    let saved = f.root.join("original-kept");
    std::fs::rename(path, &saved).unwrap();
    let mut sub = new_private(path).unwrap();
    sub.write_all(b"substitute").unwrap();
    drop(sub);
    let second = f.plan();
    assert_eq!(second["entries"][0]["objectState"], "PresentMismatch");
    assert_eq!(second["entries"][0]["deleteSupported"], false);
    assert_eq!(snapshot(&f.db), before);
    assert_eq!(std::fs::read(path).unwrap(), b"substitute");
    assert!(saved.exists());
}
#[test]
fn receive_state_never_inherits_v3_absence_release_even_when_path_missing() {
    let f = Fixture::new();
    let (_, row) = f.reserved(true, true);
    let path = row.stage().unwrap().path();
    std::fs::rename(path, f.root.join("retained-original")).unwrap();
    let before = snapshot(&f.db);
    let plan = f.plan();
    assert_eq!(
        plan["entries"][0]["nextStep"],
        "receiveStateDoesNotSupportAbsenceRelease"
    );
    assert_eq!(plan["recordedBytes"], 4096);
    assert_eq!(snapshot(&f.db), before);
}
#[cfg(target_os = "linux")]
#[test]
fn anonymous_allocation_stays_unobservable_and_fully_charged() {
    let f = Fixture::new();
    let fence = OwnerFence::acquire(&f.db).unwrap();
    let mut db = fence.open_connection().unwrap();
    let j = f.job();
    let key = JobKey::from_job(&j);
    let (_, s) = db.journal().unwrap().admit(j, 200).unwrap();
    db.reserve_anonymous_stage(
        &key,
        s.revision(),
        &f.policy,
        Arc::default(),
        InventoryLimits::default(),
    )
    .unwrap();
    drop(db);
    drop(fence);
    let before = snapshot(&f.db);
    let p = f.plan();
    assert_eq!(
        p["entries"][0]["nextStep"],
        "anonymousDebtCannotBeReleasedByAbsence"
    );
    assert_eq!(p["recordedBytes"], 4096);
    assert_eq!(p["recordedSlots"], 1);
    assert_eq!(snapshot(&f.db), before);
}
#[test]
fn empty_and_unsupported_databases_are_not_initialized_or_upgraded() {
    let f = Fixture::new();
    let rt = Runtime::new(f.policy.clone());
    let before = std::fs::read(&f.db).unwrap();
    assert!(
        rt.plan_fleet_disposal(&f.db, std::slice::from_ref(&f.root))
            .is_err()
    );
    assert_eq!(std::fs::read(&f.db).unwrap(), before);
    f.reserved(false, false);
    let c = Connection::open(&f.db).unwrap();
    c.execute("UPDATE ferroc_fleet_meta SET version=99", [])
        .unwrap();
    drop(c);
    let before = snapshot(&f.db);
    assert!(
        rt.plan_fleet_disposal(&f.db, std::slice::from_ref(&f.root))
            .is_err()
    );
    assert_eq!(snapshot(&f.db), before);
}
#[test]
fn live_fence_and_declared_scope_conflicts_refuse_without_changing_rows() {
    let f = Fixture::new();
    f.reserved(false, false);
    let before = snapshot(&f.db);
    let rt = Runtime::new(f.policy.clone());
    let held = OwnerFence::acquire(&f.db).unwrap();
    assert!(
        rt.plan_fleet_disposal(&f.db, std::slice::from_ref(&f.root))
            .is_err()
    );
    drop(held);
    let other = f.root.join("other");
    make_directory(&other).unwrap();
    assert!(rt.plan_fleet_disposal(&f.db, &[other]).is_err());
    assert_eq!(snapshot(&f.db), before);
    let mut denied = f.policy.clone();
    denied.roots = vec![f.root.join("nowhere")];
    let denied = Runtime::new(denied);
    assert!(
        denied
            .plan_fleet_disposal(&f.db, std::slice::from_ref(&f.root))
            .is_err()
    );
    assert_eq!(snapshot(&f.db), before);
}
#[test]
fn observation_does_not_take_write_transaction_under_sql_writer() {
    let f = Fixture::new();
    f.reserved(false, false);
    let c = Connection::open(&f.db).unwrap();
    c.execute_batch("PRAGMA journal_mode=DELETE; BEGIN IMMEDIATE;")
        .unwrap();
    let p = f.plan();
    assert_eq!(p["recordedBytes"], 4096);
    c.execute_batch("ROLLBACK").unwrap();
}
#[test]
fn unknown_stage_is_reported_and_never_authorized_for_cleanup() {
    let f = Fixture::new();
    f.reserved(false, false);
    let path = f.root.join(".ferroc-fleet-orphan");
    let mut file = new_private(&path).unwrap();
    file.write_all(b"unowned").unwrap();
    drop(file);
    let p = f.plan();
    assert_eq!(p["inventoryComplete"], false);
    assert!(
        p["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["kind"] == "UnknownStage")
    );
    assert_eq!(p["deleteSupported"], false);
    assert_eq!(std::fs::read(path).unwrap(), b"unowned");
}
#[tokio::test]
async fn runtime_shutdown_closes_plan_admission() {
    let f = Fixture::new();
    f.reserved(false, false);
    let rt = Runtime::new(f.policy.clone());
    rt.shutdown().await;
    assert!(
        rt.plan_fleet_disposal(&f.db, std::slice::from_ref(&f.root))
            .is_err()
    );
}
#[test]
fn hardlinked_database_is_refused_and_original_bytes_preserved() {
    let f = Fixture::new();
    f.reserved(false, false);
    let alias = f.root.join("alias.db");
    std::fs::hard_link(&f.db, &alias).unwrap();
    let before = std::fs::read(&f.db).unwrap();
    let rt = Runtime::new(f.policy.clone());
    assert!(
        rt.plan_fleet_disposal(&alias, std::slice::from_ref(&f.root))
            .is_err()
    );
    assert_eq!(std::fs::read(&f.db).unwrap(), before);
}
#[test]
fn commit_intent_and_completed_receipt_never_become_disposal_permission() {
    let f = Fixture::new();
    let fence = OwnerFence::acquire(&f.db).unwrap();
    let mut db = fence.open_connection().unwrap();
    let job = f.job();
    let binding = crate::fleet::protocol::Binding {
        fleet_id: job.fleet_id,
        source_device: job.source_device,
        target_device: job.target_device,
        source_session: Uuid::new_v4(),
        target_session: Uuid::new_v4(),
        transfer_id: job.transfer_id,
        file_id: job.file_id,
        authorization_id: Uuid::new_v4(),
        key_epoch: Uuid::new_v4(),
    };
    let key = JobKey::from_job(&job);
    let (_, s) = db.journal().unwrap().admit(job, 200).unwrap();
    let s = db
        .reserve_stage(
            &key,
            s.revision(),
            &f.policy,
            Arc::default(),
            InventoryLimits::default(),
        )
        .unwrap();
    let s = db
        .create_reserved_stage(&key, s.revision(), &f.policy, Arc::default())
        .unwrap();
    let s = db
        .journal()
        .unwrap()
        .begin_receive(&key, s.revision())
        .unwrap();
    let s = db
        .journal()
        .unwrap()
        .progress(&key, s.revision(), 4096)
        .unwrap();
    let s = db
        .journal()
        .unwrap()
        .seal_data(&key, s.revision(), binding.clone())
        .unwrap();
    let s = db
        .journal()
        .unwrap()
        .reserve_sealed_commit(&key, s.revision(), binding.clone())
        .unwrap();
    let view = reconcile::observe(&s, &db.fence, &f.policy).unwrap().0;
    assert_eq!(next_step(&s, Some(&view)), "preserveCommitOrReceipt");
    // Journal transitions are a metadata fixture, not a file-publication proof.
    let s = db
        .journal()
        .unwrap()
        .mark_publication_attempt(&key, s.revision())
        .unwrap();
    let allocation = s.stage().unwrap().allocation().unwrap();
    let file = allocation.file_id().unwrap().to_owned();
    let parent = allocation.parent_id().to_owned();
    let s = db
        .journal()
        .unwrap()
        .record_target_observation(
            &key,
            s.revision(),
            binding.clone(),
            file.clone(),
            parent.clone(),
        )
        .unwrap();
    let s = db
        .journal()
        .unwrap()
        .settle_live_target(&key, s.revision(), binding, file, parent)
        .unwrap();
    let receipt = serde_json::to_value(s.receipt().unwrap()).unwrap();
    drop(db);
    drop(fence);
    let before = snapshot(&f.db);
    let plan = f.plan();
    assert_eq!(plan["entries"][0]["nextStep"], "preserveReceiptHistory");
    assert_eq!(plan["entries"][0]["hasReceipt"], true);
    assert_eq!(plan["recordedBytes"], 0);
    assert_eq!(plan["recordedSlots"], 0);
    assert_eq!(snapshot(&f.db), before);
    let fence = OwnerFence::acquire(&f.db).unwrap();
    let mut db = fence.open_observation_connection().unwrap();
    let rows = Journal::inventory_rows(&mut db.connection, &db.fence).unwrap();
    assert_eq!(
        serde_json::to_value(rows[0].receipt().unwrap()).unwrap(),
        receipt
    );
}
#[cfg(target_os = "linux")]
#[test]
fn private_permission_and_symlink_failures_preserve_stage_and_debt() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let f = Fixture::new();
    let (_, row) = f.reserved(true, false);
    let stage = row.stage().unwrap().path();
    let before = snapshot(&f.db);
    std::fs::set_permissions(stage, std::fs::Permissions::from_mode(0o644)).unwrap();
    let p = f.plan();
    assert_eq!(p["entries"][0]["objectState"], "UnsafeOrUnreadable");
    assert_eq!(p["entries"][0]["canRequestAbsenceRelease"], false);
    assert_eq!(snapshot(&f.db), before);
    let alias = f.root.join("symlink.db");
    symlink(&f.db, &alias).unwrap();
    let rt = Runtime::new(f.policy.clone());
    assert!(
        rt.plan_fleet_disposal(&alias, std::slice::from_ref(&f.root))
            .is_err()
    );
    assert!(stage.exists());
}
#[test]
fn zero_byte_reservation_preserves_its_slot_until_explicit_release() {
    let f = Fixture::new();
    let fence = OwnerFence::acquire(&f.db).unwrap();
    let owner = fence.owner();
    let mut db = fence.open_connection().unwrap();
    let mut job = f.job();
    job.bytes_total = 0;
    let key = JobKey::from_job(&job);
    let (_, s) = db.journal().unwrap().admit(job, 200).unwrap();
    db.reserve_stage(
        &key,
        s.revision(),
        &f.policy,
        Arc::default(),
        InventoryLimits::default(),
    )
    .unwrap();
    drop(db);
    drop(fence);
    let p = f.plan();
    assert_eq!(p["recordedBytes"], 0);
    assert_eq!(p["recordedSlots"], 1);
    let done = release(&f, owner, p["entries"][0]["digest"].as_str().unwrap()).unwrap();
    assert_eq!(done["recordedSlots"], 0);
}
#[test]
#[ignore = "explicit stock CLI operator flow; requires FERROC_TEST_BINARY"]
fn native_cli_plan_then_explicit_absence_release_roundtrip() {
    use std::process::Command;
    let binary = std::env::var_os("FERROC_TEST_BINARY").expect("explicit same-source CLI");
    let f = Fixture::new();
    let (owner, _) = f.reserved(false, false);
    let before = snapshot(&f.db);
    let plan = Command::new(&binary)
        .args([
            "--no-transfers",
            "--allow-dir",
            f.root.to_str().unwrap(),
            "fleet-inventory",
            "--db",
            f.db.to_str().unwrap(),
            "--root",
            f.root.to_str().unwrap(),
            "--disposal-plan",
        ])
        .output()
        .unwrap();
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let p: Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(snapshot(&f.db), before);
    assert_eq!(p["authority"], false);
    let done = Command::new(&binary)
        .args([
            "--allow-dir",
            f.root.to_str().unwrap(),
            "fleet-release",
            "--db",
            f.db.to_str().unwrap(),
            "--root",
            f.root.to_str().unwrap(),
            "--recover-owner",
            &owner.to_string(),
            "--release",
            "--digest",
            p["entries"][0]["digest"].as_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let done: Value = serde_json::from_slice(&done.stdout).unwrap();
    assert_eq!(done["recordedBytes"], 0);
    assert_eq!(done["recordedSlots"], 0);
    assert_eq!(f.plan()["entries"][0]["nextStep"], "noLiveAllocation");
    println!(
        "DISPOSAL_CLI_REAL_ROUNDTRIP={}",
        serde_json::to_string(&json!({"plan":p,"released":done})).unwrap()
    );
}

#[test]
fn explicit_flag_isolated_from_recovery_and_default_inventory() {
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: crate::fleet::inventory_cli::InventoryArgs,
    }
    let f = Fixture::new();
    f.reserved(false, false);
    let rt = Runtime::new(f.policy.clone());
    let args = Cli::try_parse_from([
        "inventory",
        "--db",
        f.db.to_str().unwrap(),
        "--root",
        f.root.to_str().unwrap(),
        "--disposal-plan",
    ])
    .unwrap();
    let value = crate::fleet::inventory_cli::run(&rt, args.args).unwrap();
    assert_eq!(value["observationScope"], "localDisposalReadSequence");
    let bad = Cli::try_parse_from([
        "inventory",
        "--db",
        f.db.to_str().unwrap(),
        "--root",
        f.root.to_str().unwrap(),
        "--disposal-plan",
        "--recovery-draft",
        &"0".repeat(64),
        "--expected-owner",
        &Uuid::new_v4().to_string(),
        "--expected-revision",
        "1",
    ]);
    assert!(bad.is_err());
}
