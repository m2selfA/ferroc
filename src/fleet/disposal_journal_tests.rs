use super::*;
use crate::config::Policy;
use crate::fleet::{
    fence::{FencedConnection, OwnerFence},
    identity::{make_directory, new_private},
    inventory::InventoryLimits,
    job::RoutePolicy,
    protocol::{Binding, device_digest},
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
struct Fixture {
    _t: tempfile::TempDir,
    root: PathBuf,
    path: PathBuf,
    policy: Policy,
}
impl Fixture {
    fn new() -> Self {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("private");
        make_directory(&root).unwrap();
        let path = root.join("host.db");
        drop(new_private(&path).unwrap());
        let policy = Policy::new(vec![root.clone()], false).unwrap();
        Self {
            _t: t,
            root,
            path,
            policy,
        }
    }
    fn received(&self, retained: bool) -> (Uuid, Snapshot) {
        let f = OwnerFence::acquire(&self.path).unwrap();
        let mut db = f.open_connection().unwrap();
        let job = JobSpec {
            version: crate::fleet::job::JOB_VERSION,
            fleet_id: Uuid::new_v4(),
            source_device: device_digest("source").unwrap(),
            target_device: device_digest("target").unwrap(),
            transfer_id: Uuid::new_v4(),
            file_id: Uuid::new_v4(),
            source_path: self.root.join("source.bin").to_str().unwrap().into(),
            destination_path: self.root.join("target.bin").to_str().unwrap().into(),
            bytes_total: 4096,
            sha256: [3; 32],
            overwrite: false,
            pre_image_sha256: None,
            route: RoutePolicy::RelayOnly,
            deadline_ms: 60100,
            idempotency_key: "received-disposal".into(),
        };
        let k = JobKey::from_job(&job);
        let (_, s) = db.journal().unwrap().admit(job, 200).unwrap();
        let s = db
            .reserve_stage(
                &k,
                s.revision(),
                &self.policy,
                Arc::default(),
                InventoryLimits::default(),
            )
            .unwrap();
        let s = db
            .create_reserved_stage(&k, s.revision(), &self.policy, Arc::default())
            .unwrap();
        let mut s = db
            .journal()
            .unwrap()
            .begin_receive(&k, s.revision())
            .unwrap();
        let b = Binding {
            fleet_id: s.job().fleet_id,
            source_device: s.job().source_device,
            target_device: s.job().target_device,
            source_session: Uuid::new_v4(),
            target_session: Uuid::new_v4(),
            transfer_id: s.job().transfer_id,
            file_id: s.job().file_id,
            authorization_id: Uuid::new_v4(),
            key_epoch: Uuid::new_v4(),
        };
        if retained {
            s = db
                .journal()
                .unwrap()
                .enable_retained(&k, s.revision(), b.clone())
                .unwrap();
        }
        std::fs::write(s.stage().unwrap().path(), b"abc").unwrap();
        s = db.journal().unwrap().progress(&k, s.revision(), 3).unwrap();
        if retained {
            s = db
                .journal()
                .unwrap()
                .record_prefix(
                    &k,
                    s.revision(),
                    3,
                    Sha256::digest(b"abc").into(),
                    [5; 32],
                    b,
                )
                .unwrap();
        }
        (f.owner(), s)
    }
    fn open(&self) -> FencedConnection {
        OwnerFence::acquire(&self.path)
            .unwrap()
            .open_connection()
            .unwrap()
    }
}
fn begin(db: &mut FencedConnection, old: Uuid, s: &Snapshot) -> Result<Snapshot> {
    db.journal()?.begin_received_disposal(
        &JobKey::from_job(s.job()),
        old,
        s.revision(),
        s.stage().unwrap().allocation().unwrap().file_id().unwrap(),
        3,
        Sha256::digest(b"abc").into(),
    )
}
fn read(db: &mut FencedConnection, s: &Snapshot) -> Snapshot {
    db.journal()
        .unwrap()
        .get(&JobKey::from_job(s.job()))
        .unwrap()
        .unwrap()
}
fn encoded(s: &Snapshot) -> String {
    serde_json::to_string(s).unwrap()
}
#[test]
fn disposal_plan_reports_platform_limit_and_preserves_intent_and_history() {
    let f = Fixture::new();
    let (old, s) = f.received(true);
    let mut db = f.open();
    let pending = begin(&mut db, old, &s).unwrap();
    drop(db);
    let runtime = crate::runtime::Runtime::new(f.policy.clone());
    let raw = std::fs::read(&f.path).unwrap();
    let report = runtime
        .plan_fleet_disposal(&f.path, std::slice::from_ref(&f.root))
        .unwrap();
    let expected = if cfg!(windows) {
        "explicitDisposalContinuationRequired"
    } else {
        "preserveDisposalIntentUnsupportedPlatform"
    };
    assert_eq!(report["entries"][0]["nextStep"], expected);
    assert_eq!(
        report["entries"][0]["disposal"],
        serde_json::to_value(pending.disposal()).unwrap()
    );
    assert_eq!(report["recordedBytes"], 4096);
    assert_eq!(report["recordedSlots"], 1);
    assert_eq!(std::fs::read(&f.path).unwrap(), raw);
    let mut db = f.open();
    assert_eq!(encoded(&read(&mut db, &s)), encoded(&pending));
    // Reopening uses a new fence owner; observation did not adopt the intent.
    let pending = db
        .journal()
        .unwrap()
        .adopt_received_disposal(
            &JobKey::from_job(s.job()),
            pending.owner(),
            pending.revision(),
            pending.disposal().unwrap().id(),
        )
        .unwrap();
    std::fs::rename(
        s.stage().unwrap().path(),
        f.root.join("original-saved-for-observation"),
    )
    .unwrap();
    let done = db
        .journal()
        .unwrap()
        .finish_received_disposal(
            &JobKey::from_job(s.job()),
            pending.revision(),
            pending.disposal().unwrap().id(),
            &f.policy,
        )
        .unwrap();
    drop(db);
    let raw = std::fs::read(&f.path).unwrap();
    let report = runtime
        .plan_fleet_disposal(&f.path, std::slice::from_ref(&f.root))
        .unwrap();
    assert_eq!(report["entries"][0]["nextStep"], "preserveDisposalHistory");
    assert_eq!(
        report["entries"][0]["disposal"],
        serde_json::to_value(done.disposal()).unwrap()
    );
    assert_eq!(report["recordedSlots"], 0);
    assert_eq!(std::fs::read(&f.path).unwrap(), raw);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "actual Linux maintenance refusal and supported absence CLI; FERROC_TEST_BINARY"]
fn stock_linux_disposal_modes_refuse_without_mutation_or_fence_acquisition() {
    use std::collections::BTreeMap;
    fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(root)
            .unwrap()
            .map(|e| {
                let p = e.unwrap().path();
                assert!(p.is_file());
                (
                    p.file_name().unwrap().to_str().unwrap().to_owned(),
                    std::fs::read(&p).unwrap(),
                )
            })
            .collect()
    }
    let binary = std::env::var_os("FERROC_TEST_BINARY").expect("same-source CLI");
    for mode in [
        "--discard-empty-stage",
        "--discard-stage",
        "--discard-received-stage",
        "--confirm-disposal-absence",
    ] {
        let f = Fixture::new();
        let (old, s) = f.received(true);
        let selected = if mode == "--confirm-disposal-absence" {
            let mut db = f.open();
            begin(&mut db, old, &s).unwrap()
        } else {
            s.clone()
        };
        let digest: String = selected
            .job()
            .digest()
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let fid = selected
            .stage()
            .unwrap()
            .allocation()
            .unwrap()
            .file_id()
            .unwrap()
            .to_owned();
        let mut args = vec![
            "--no-transfers".into(),
            "--allow-dir".into(),
            f.root.display().to_string(),
            "fleet-release".into(),
            "--db".into(),
            f.path.display().to_string(),
            "--root".into(),
            f.root.display().to_string(),
            "--release".into(),
            "--recover-owner".into(),
            selected.owner().to_string(),
            "--digest".into(),
            digest,
            "--expected-revision".into(),
            selected.revision().to_string(),
            "--expected-file-id".into(),
            fid,
            mode.into(),
        ];
        if mode != "--discard-empty-stage" {
            let sha: String = Sha256::digest(b"abc")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            args.extend([
                "--expected-bytes".into(),
                "3".into(),
                "--expected-sha256".into(),
                sha,
            ]);
        }
        if let Some(d) = selected.disposal() {
            args.extend(["--disposal-intent".into(), d.id().to_string()]);
        }
        // Hold the actual native fence to show rejection precedes host open.
        let held = OwnerFence::acquire(&f.path).unwrap();
        let before = tree(&f.root);
        let output = std::process::Command::new(&binary)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("only on Windows"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        assert_eq!(tree(&f.root), before);
        drop(held);
        let mut db = f.open();
        assert_eq!(encoded(&read(&mut db, &s)), encoded(&selected));
        assert_eq!(
            db.inventory(
                &f.policy,
                std::slice::from_ref(&f.root),
                Arc::default(),
                InventoryLimits::default()
            )
            .unwrap()
            .recorded_usage(),
            (4096, 1)
        );
        drop(db);
        println!(
            "LINUX_DISPOSAL_REFUSED mode={mode} native_fence_held=true complete_tree_unchanged=true debt=4096,1"
        );
    }
    // An absent pre-DATA reservation is still supported: no object is deleted.
    let f = Fixture::new();
    let fence = OwnerFence::acquire(&f.path).unwrap();
    let mut db = fence.open_connection().unwrap();
    let old = fence.owner();
    let job = JobSpec {
        version: crate::fleet::job::JOB_VERSION,
        fleet_id: Uuid::new_v4(),
        source_device: device_digest("source").unwrap(),
        target_device: device_digest("target").unwrap(),
        transfer_id: Uuid::new_v4(),
        file_id: Uuid::new_v4(),
        source_path: f.root.join("source").display().to_string(),
        destination_path: f.root.join("target").display().to_string(),
        bytes_total: 4096,
        sha256: [0; 32],
        overwrite: false,
        pre_image_sha256: None,
        route: RoutePolicy::RelayOnly,
        deadline_ms: 60100,
        idempotency_key: "linux-absent".into(),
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
    drop(db);
    drop(fence);
    let digest: String = s
        .job()
        .digest()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let output = std::process::Command::new(&binary)
        .args([
            "--no-transfers",
            "--allow-dir",
            f.root.to_str().unwrap(),
            "fleet-release",
            "--db",
            f.path.to_str().unwrap(),
            "--root",
            f.root.to_str().unwrap(),
            "--release",
            "--recover-owner",
            &old.to_string(),
            "--digest",
            &digest,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["recordedBytes"], 0);
    assert_eq!(value["recordedSlots"], 0);
    println!("LINUX_ABSENCE_RELEASE_CONTROL={value}");
}

#[test]
fn intent_preserves_all_debt_received_and_checkpoint_then_absence_finishes() {
    let f = Fixture::new();
    let (old, s) = f.received(true);
    let mut db = f.open();
    let pending = begin(&mut db, old, &s).unwrap();
    let k = JobKey::from_job(s.job());
    assert_eq!(pending.version, 14);
    assert_eq!(pending.phase(), Phase::CancelRequested);
    assert_eq!(pending.received(), 3);
    assert_eq!(pending.stage(), s.stage());
    assert_eq!(pending.retained_stage(), s.retained_stage());
    assert!(pending.receipt().is_none());
    assert_eq!(
        db.inventory(
            &f.policy,
            std::slice::from_ref(&f.root),
            Arc::default(),
            InventoryLimits::default()
        )
        .unwrap()
        .recorded_usage(),
        (4096, 1)
    );
    let id = pending.disposal().unwrap().id();
    assert!(
        db.journal()
            .unwrap()
            .finish_received_disposal(&k, pending.revision(), id, &f.policy)
            .is_err()
    );
    // Simulated external namespace disappearance, preserving bytes at another name.
    std::fs::rename(s.stage().unwrap().path(), f.root.join("preserved-for-test")).unwrap();
    let done = db
        .journal()
        .unwrap()
        .finish_received_disposal(&k, pending.revision(), id, &f.policy)
        .unwrap();
    assert_eq!(done.received(), 3);
    assert_eq!(done.retained_stage(), s.retained_stage());
    assert_eq!(done.disposal_origin(), s.stage());
    assert!(done.stage().is_none());
    assert_eq!(done.phase(), Phase::Cancelled);
    assert!(done.disposal().unwrap().completed());
    assert!(done.absence_release().is_none());
    assert!(done.receipt().is_none());
    assert_eq!(
        db.inventory(
            &f.policy,
            std::slice::from_ref(&f.root),
            Arc::default(),
            InventoryLimits::default()
        )
        .unwrap()
        .recorded_usage(),
        (0, 0)
    );
    let history = Journal::local_target_history(&mut db.connection, &db.fence, &k)
        .unwrap()
        .unwrap();
    assert!(!history.target_settled_locally());
    assert_eq!(history.remote_ack_delivery(), RemoteAckDelivery::Unknown);
    assert!(
        db.journal()
            .unwrap()
            .finish_received_disposal(&k, done.revision(), id, &f.policy)
            .is_err()
    );
}
#[test]
fn reopened_intent_needs_exact_selection_and_does_not_resurrect_data() {
    let f = Fixture::new();
    let (old, s) = f.received(true);
    let mut db = f.open();
    let p = begin(&mut db, old, &s).unwrap();
    let id = p.disposal().unwrap().id();
    let k = JobKey::from_job(s.job());
    drop(db);
    let mut db = f.open();
    let before = encoded(&read(&mut db, &s));
    assert!(
        db.journal()
            .unwrap()
            .adopt_received_disposal(&k, p.owner(), p.revision(), Uuid::new_v4())
            .is_err()
    );
    assert_eq!(encoded(&read(&mut db, &s)), before);
    assert!(
        db.journal()
            .unwrap()
            .recover_stopped_owner(p.owner())
            .unwrap()
            .is_empty()
    );
    assert_eq!(encoded(&read(&mut db, &s)), before);
    assert!(
        db.journal()
            .unwrap()
            .recover_retained_job(&k, p.owner(), p.revision())
            .is_err()
    );
    let adopted = db
        .journal()
        .unwrap()
        .adopt_received_disposal(&k, p.owner(), p.revision(), id)
        .unwrap();
    assert_ne!(adopted.owner(), p.owner());
    assert_eq!(adopted.disposal().unwrap().bytes(), 3);
    assert!(
        db.journal()
            .unwrap()
            .progress(&k, adopted.revision(), 4)
            .is_err()
    );
    assert!(
        db.journal()
            .unwrap()
            .cancel(&k, adopted.revision())
            .is_err()
    );
    let inv = db
        .inspect_allocation(&k, &f.policy, Arc::default())
        .unwrap();
    assert!(!inv.eligible_for_absence_release());
}
#[test]
fn ignored_or_rewritten_sql_intent_is_rejected_before_commit() {
    for trigger in [
        "CREATE TRIGGER suppress BEFORE UPDATE ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(IGNORE); END;",
        "CREATE TRIGGER rewrite AFTER UPDATE ON ferroc_fleet_jobs_v1 BEGIN UPDATE ferroc_fleet_jobs_v1 SET body=OLD.body,revision=OLD.revision; END;",
        "CREATE TRIGGER lower AFTER UPDATE ON ferroc_fleet_meta BEGIN UPDATE ferroc_fleet_meta SET version=13; END;",
    ] {
        let f = Fixture::new();
        let (old, s) = f.received(false);
        let mut db = f.open();
        let schema: i64 = db
            .connection
            .query_row("SELECT version FROM ferroc_fleet_meta", [], |r| r.get(0))
            .unwrap();
        db.connection.execute_batch(trigger).unwrap();
        assert!(begin(&mut db, old, &s).is_err());
        assert_eq!(encoded(&read(&mut db, &s)), encoded(&s));
        assert_eq!(std::fs::read(s.stage().unwrap().path()).unwrap(), b"abc");
        assert_eq!(
            db.connection
                .query_row("SELECT version FROM ferroc_fleet_meta", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            schema
        );
    }
}

#[test]
fn sql_abort_at_intent_or_finish_retains_transactional_schema_and_debt() {
    let f = Fixture::new();
    let (old, s) = f.received(false);
    let mut db = f.open();
    let before = encoded(&s);
    let schema: i64 = db
        .connection
        .query_row("SELECT version FROM ferroc_fleet_meta", [], |r| r.get(0))
        .unwrap();
    db.connection.execute_batch("CREATE TRIGGER fail_disposal BEFORE UPDATE ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(ABORT,'fixture refusal'); END;").unwrap();
    assert!(begin(&mut db, old, &s).is_err());
    assert_eq!(encoded(&read(&mut db, &s)), before);
    assert_eq!(
        db.connection
            .query_row("SELECT version FROM ferroc_fleet_meta", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        schema
    );
    db.connection
        .execute_batch("DROP TRIGGER fail_disposal")
        .unwrap();
    let p = begin(&mut db, old, &s).unwrap();
    std::fs::rename(s.stage().unwrap().path(), f.root.join("kept")).unwrap();
    db.connection.execute_batch("CREATE TRIGGER fail_finish BEFORE UPDATE ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(ABORT,'fixture refusal'); END;").unwrap();
    assert!(
        db.journal()
            .unwrap()
            .finish_received_disposal(
                &JobKey::from_job(s.job()),
                p.revision(),
                p.disposal().unwrap().id(),
                &f.policy
            )
            .is_err()
    );
    assert_eq!(encoded(&read(&mut db, &s)), encoded(&p));
    assert_eq!(
        db.inventory(
            &f.policy,
            std::slice::from_ref(&f.root),
            Arc::default(),
            InventoryLimits::default()
        )
        .unwrap()
        .recorded_usage(),
        (4096, 1)
    );
}
#[test]
fn target_presence_and_stage_substitution_block_absence_finalization() {
    let f = Fixture::new();
    let (old, s) = f.received(false);
    let mut db = f.open();
    let p = begin(&mut db, old, &s).unwrap();
    let path = s.stage().unwrap().path();
    std::fs::rename(path, f.root.join("original")).unwrap();
    drop(new_private(path).unwrap());
    let k = JobKey::from_job(s.job());
    let id = p.disposal().unwrap().id();
    assert!(
        db.journal()
            .unwrap()
            .finish_received_disposal(&k, p.revision(), id, &f.policy)
            .is_err()
    );
    std::fs::rename(path, f.root.join("substitute")).unwrap();
    drop(new_private(Path::new(&s.job().destination_path)).unwrap());
    assert!(
        db.journal()
            .unwrap()
            .finish_received_disposal(&k, p.revision(), id, &f.policy)
            .is_err()
    );
    assert_eq!(encoded(&read(&mut db, &s)), encoded(&p));
}
#[test]
fn corrupted_or_downgraded_disposal_cannot_be_read_as_no_debt() {
    let f = Fixture::new();
    let (old, s) = f.received(true);
    let mut db = f.open();
    let p = begin(&mut db, old, &s).unwrap();
    let key = JobKey::from_job(s.job());
    let body = encoded(&p);
    for field in ["received", "stage", "receipt", "version"] {
        let mut bad: serde_json::Value = serde_json::from_str(&body).unwrap();
        match field {
            "received" => bad[field] = serde_json::json!(0),
            "stage" => bad[field] = serde_json::Value::Null,
            "receipt" => bad["disposal"]["job_digest"] = serde_json::json!(vec![0; 32]),
            _ => bad[field] = serde_json::json!(4),
        };
        db.connection
            .execute("UPDATE ferroc_fleet_jobs_v1 SET body=?1", [bad.to_string()])
            .unwrap();
        assert!(db.journal().unwrap().get(&key).is_err(), "{field}");
        db.connection
            .execute("UPDATE ferroc_fleet_jobs_v1 SET body=?1", [&body])
            .unwrap();
    }
    db.connection
        .execute("UPDATE ferroc_fleet_meta SET version=13", [])
        .unwrap();
    assert!(db.journal().unwrap().get(&key).is_err());
}
#[test]
fn all_legacy_target_schema_promotions_preserve14() {
    let snippets = [
        include_str!("journal.rs"),
        include_str!("checkpoint_journal.rs"),
        include_str!("journal_migration.rs"),
    ];
    let regex = regex::Regex::new(r#"\"(UPDATE ferroc_fleet_meta SET version[^\"]+)\""#).unwrap();
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE ferroc_fleet_meta(version INTEGER);INSERT INTO ferroc_fleet_meta VALUES(14)",
    )
    .unwrap();
    let mut count = 0;
    for text in snippets {
        for m in regex.captures_iter(text) {
            assert_eq!(c.execute(&m[1], []).unwrap(), 1, "{}", &m[1]);
            assert_eq!(
                c.query_row("SELECT version FROM ferroc_fleet_meta", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                14
            );
            count += 1;
        }
    }
    assert_eq!(
        count, 12,
        "every legacy promotion plus checkpoint self-update must be covered"
    );
}
#[test]
fn invalid_selector_and_oversized_approval_leave_row_and_schema_unchanged() {
    let f = Fixture::new();
    let (old, s) = f.received(false);
    let mut db = f.open();
    let key = JobKey::from_job(s.job());
    let before = encoded(&s);
    let fid = s.stage().unwrap().allocation().unwrap().file_id().unwrap();
    assert!(
        db.journal()
            .unwrap()
            .begin_received_disposal(
                &key,
                old,
                s.revision() + 1,
                fid,
                3,
                Sha256::digest(b"abc").into()
            )
            .is_err()
    );
    assert!(
        db.journal()
            .unwrap()
            .begin_received_disposal(
                &key,
                old,
                s.revision(),
                "wrong",
                3,
                Sha256::digest(b"abc").into()
            )
            .is_err()
    );
    assert!(
        db.journal()
            .unwrap()
            .begin_received_disposal(&key, old, s.revision(), fid, 1u64 << 31, [0; 32])
            .is_err()
    );
    assert_eq!(encoded(&read(&mut db, &s)), before);
}
#[test]
#[ignore = "actual old schema13 reader; requires FERROC_OLD_TEST_BINARY"]
fn actual_schema13_reader_accepts_old_then_refuses14_without_row_mutation() {
    let bin = std::env::var_os("FERROC_OLD_TEST_BINARY").expect("archived CLI");
    let f = Fixture::new();
    let (old, s) = f.received(false);
    let call = || {
        std::process::Command::new(&bin)
            .args([
                "--allow-dir",
                f.root.to_str().unwrap(),
                "fleet-inventory",
                "--db",
                f.path.to_str().unwrap(),
                "--root",
                f.root.to_str().unwrap(),
            ])
            .output()
            .unwrap()
    };
    assert!(call().status.success());
    let mut db = f.open();
    let pending = begin(&mut db, old, &s).unwrap();
    drop(db);
    let result = call();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("schema"));
    let mut db = f.open();
    assert_eq!(encoded(&read(&mut db, &s)), encoded(&pending));
    println!(
        "OLD_READER14_REJECTED={}",
        String::from_utf8_lossy(&result.stderr)
    );
}
