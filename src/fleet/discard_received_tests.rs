use super::*;
use crate::fleet::{
    fence::OwnerFence,
    identity::{make_directory, new_private},
    inventory::InventoryLimits,
    job::{JobSpec, RoutePolicy},
    protocol::device_digest,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
struct Fixture {
    _temp: tempfile::TempDir,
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
            _temp: t,
            root,
            path,
            policy,
        }
    }
    fn receive(&self, data: &[u8]) -> (Uuid, Snapshot) {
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
            bytes_total: (data.len() as u64).max(4096),
            sha256: [7; 32],
            overwrite: false,
            pre_image_sha256: None,
            route: RoutePolicy::RelayOnly,
            deadline_ms: 60100,
            idempotency_key: "received-discard".into(),
        };
        let key = JobKey::from_job(&job);
        let (_, s) = db.journal().unwrap().admit(job, 200).unwrap();
        let s = db
            .reserve_stage(
                &key,
                s.revision(),
                &self.policy,
                Arc::default(),
                InventoryLimits::default(),
            )
            .unwrap();
        let s = db
            .create_reserved_stage(&key, s.revision(), &self.policy, Arc::default())
            .unwrap();
        let s = db
            .journal()
            .unwrap()
            .begin_receive(&key, s.revision())
            .unwrap();
        std::fs::write(s.stage().unwrap().path(), data).unwrap();
        let s = db
            .journal()
            .unwrap()
            .progress(&key, s.revision(), data.len() as u64)
            .unwrap();
        (f.owner(), s)
    }
    fn open(&self) -> FencedConnection {
        OwnerFence::acquire(&self.path)
            .unwrap()
            .open_connection()
            .unwrap()
    }
}
fn approval(s: &Snapshot, data: &[u8], confirm_absent: bool) -> ReceivedDisposalApproval {
    ReceivedDisposalApproval {
        stopped_owner: s.owner(),
        expected_revision: s.revision(),
        file_id: s
            .stage()
            .unwrap()
            .allocation()
            .unwrap()
            .file_id()
            .unwrap()
            .into(),
        bytes: data.len() as u64,
        sha256: Sha256::digest(data).into(),
        intent: s.disposal().map(|d| d.id()),
        confirm_absent,
    }
}
fn key(s: &Snapshot) -> JobKey {
    JobKey::from_job(s.job())
}
fn current(db: &mut FencedConnection, s: &Snapshot) -> Snapshot {
    Journal::existing_fenced(&mut db.connection, &db.fence)
        .unwrap()
        .get(&key(s))
        .unwrap()
        .unwrap()
}
fn encoded(s: &Snapshot) -> String {
    serde_json::to_string(s).unwrap()
}
#[test]
fn original_process_exits_after_intent_or_deletion_then_new_owner_finishes() {
    for point in ["intent", "deleted"] {
        let f = Fixture::new();
        let data = b"abc";
        let (_, s) = f.receive(data);
        let log = f.root.join("crash-output.txt");
        let out = new_private(&log).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "fleet::discard_received::tests::received_disposal_crash_child",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env("FERROC_DISPOSAL_CRASH_DB", &f.path)
            .env("FERROC_DISPOSAL_CRASH_POINT", point)
            .stdout(std::process::Stdio::from(out.try_clone().unwrap()))
            .stderr(std::process::Stdio::from(out))
            .spawn()
            .unwrap();
        let pid = child.id();
        let start = std::time::Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if start.elapsed() > Duration::from_secs(20) {
                let _ = child.kill();
                let _ = child.wait();
                panic!(
                    "disposal child timeout: {}",
                    std::fs::read_to_string(&log).unwrap_or_default()
                );
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(
            status.code(),
            Some(23),
            "{}",
            std::fs::read_to_string(&log).unwrap()
        );
        let mut db = f.open();
        let pending = current(&mut db, &s);
        assert!(pending.disposal().is_some());
        assert!(!pending.disposal().unwrap().completed());
        assert_eq!(pending.received(), 3);
        assert_eq!(pending.stage(), s.stage());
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
        assert_eq!(s.stage().unwrap().path().exists(), point == "intent");
        let done = db
            .dispose_received_stage(
                &key(&s),
                &f.policy,
                Arc::default(),
                approval(&pending, data, point == "deleted"),
            )
            .unwrap();
        assert_eq!(done.received(), 3);
        assert!(done.disposal().unwrap().completed());
        assert!(done.receipt().is_none());
        assert!(done.stage().is_none());
        println!(
            "DISPOSAL_CRASH_REOPEN point={point} child_pid={pid} child_exit=23 received=3 debt_after=0"
        );
    }
}
#[test]
#[ignore = "explicit crash helper controlled by parent"]
fn received_disposal_crash_child() {
    let path = PathBuf::from(std::env::var_os("FERROC_DISPOSAL_CRASH_DB").unwrap());
    let point = std::env::var("FERROC_DISPOSAL_CRASH_POINT").unwrap();
    let policy = Policy::new(vec![path.parent().unwrap().to_owned()], false).unwrap();
    let mut db = OwnerFence::acquire(&path)
        .unwrap()
        .open_connection()
        .unwrap();
    let rows = db.journal().unwrap().rows().unwrap();
    assert_eq!(rows.len(), 1);
    let s = &rows[0];
    let result = db.dispose_received_between(
        &key(s),
        &policy,
        Arc::default(),
        approval(s, b"abc", false),
        || {
            if point == "intent" {
                std::process::exit(23);
            }
            Ok(())
        },
        || {
            if point == "deleted" {
                std::process::exit(23);
            }
            Ok(())
        },
    );
    panic!("crash helper unexpectedly returned: {result:?}");
}
#[test]
fn writer_and_post_intent_sql_fault_preserve_correct_debt_window() {
    let f = Fixture::new();
    let data = b"abc";
    let (_, s) = f.receive(data);
    let mut db = f.open();
    db.connection
        .busy_timeout(Duration::from_millis(1357))
        .unwrap();
    let writer = rusqlite::Connection::open(&f.path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let start = std::time::Instant::now();
    assert!(
        db.dispose_received_stage(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&s, data, false)
        )
        .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(std::fs::read(s.stage().unwrap().path()).unwrap(), data);
    assert_eq!(encoded(&current(&mut db, &s)), encoded(&s));
    writer.execute_batch("ROLLBACK").unwrap();
    // The readback must neither wait for the writer nor reset the restored timeout.
    assert_eq!(
        db.connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1357
    );
    let result=db.dispose_received_between(&key(&s),&f.policy,Arc::default(),approval(&s,data,false),||{writer.execute_batch("CREATE TRIGGER reject_finish BEFORE UPDATE ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(ABORT,'final SQL fault'); END;")?;Ok(())},||Ok(()));
    assert!(result.is_err());
    assert_eq!(
        db.connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1357
    );
    let pending = current(&mut db, &s);
    assert!(!pending.disposal().unwrap().completed());
    assert!(!s.stage().unwrap().path().exists());
    assert_eq!(pending.stage(), s.stage());
    assert_eq!(pending.received(), 3);
}

#[test]
fn actual_v4_stage_disposal_preserves_received_and_creates_no_receipt() {
    for size in [0, 3, 131073, 8 * 1024 * 1024] {
        let f = Fixture::new();
        let data = vec![0x3c; size];
        let (_, s) = f.receive(&data);
        let mut db = f.open();
        let mut p = f.policy.clone();
        p.allow_transfers = false;
        let done = db
            .dispose_received_stage(&key(&s), &p, Arc::default(), approval(&s, &data, false))
            .unwrap();
        assert!(!s.stage().unwrap().path().exists());
        assert_eq!(done.received(), size as u64);
        assert!(done.disposal().unwrap().completed());
        assert!(done.stage().is_none());
        assert!(done.receipt().is_none());
        assert!(done.absence_release().is_none());
        assert_eq!(
            db.inventory(
                &p,
                std::slice::from_ref(&f.root),
                Arc::default(),
                InventoryLimits::default()
            )
            .unwrap()
            .recorded_usage(),
            (0, 0)
        );
    }
}
#[test]
fn failure_after_intent_preserves_stage_and_can_reopen_same_intent() {
    let f = Fixture::new();
    let data = b"abc";
    let (_, s) = f.receive(data);
    let mut db = f.open();
    let result = db.dispose_received_between(
        &key(&s),
        &f.policy,
        Arc::default(),
        approval(&s, data, false),
        || anyhow::bail!("fixture after intent"),
        || Ok(()),
    );
    assert!(result.is_err());
    let pending = current(&mut db, &s);
    assert!(!pending.disposal().unwrap().completed());
    assert_eq!(std::fs::read(s.stage().unwrap().path()).unwrap(), data);
    assert_eq!(pending.stage(), s.stage());
    drop(db);
    let mut db = f.open();
    let done = db
        .dispose_received_stage(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&pending, data, false),
        )
        .unwrap();
    assert!(done.disposal().unwrap().completed());
    assert_eq!(done.received(), 3);
}
#[test]
fn failure_after_actual_delete_requires_explicit_absence_confirmation() {
    let f = Fixture::new();
    let data = b"abc";
    let (_, s) = f.receive(data);
    let mut db = f.open();
    assert!(
        db.dispose_received_between(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&s, data, false),
            || Ok(()),
            || anyhow::bail!("fixture after delete")
        )
        .is_err()
    );
    let pending = current(&mut db, &s);
    assert!(!s.stage().unwrap().path().exists());
    assert_eq!(pending.stage(), s.stage());
    drop(db);
    let mut db = f.open();
    let before = encoded(&current(&mut db, &s));
    assert!(
        db.dispose_received_stage(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&pending, data, false)
        )
        .is_err()
    );
    assert_eq!(encoded(&current(&mut db, &s)), before);
    let done = db
        .dispose_received_stage(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&pending, data, true),
        )
        .unwrap();
    assert!(done.disposal().unwrap().completed());
    assert!(done.receipt().is_none());
}
#[test]
fn wrong_sha_or_ads_refuses_before_any_persistent_intent() {
    for ads in [false, true] {
        let f = Fixture::new();
        let data = b"abc";
        let (_, s) = f.receive(data);
        let path = s.stage().unwrap().path();
        let alternate = PathBuf::from(format!("{}:keep", path.display()));
        let mut a = approval(&s, data, false);
        if ads {
            std::fs::write(&alternate, b"keep").unwrap();
        } else {
            a.sha256 = [0; 32];
        }
        let mut db = f.open();
        assert!(
            db.dispose_received_stage(&key(&s), &f.policy, Arc::default(), a)
                .is_err()
        );
        assert_eq!(encoded(&current(&mut db, &s)), encoded(&s));
        assert_eq!(std::fs::read(path).unwrap(), data);
        if ads {
            assert_eq!(std::fs::read(alternate).unwrap(), b"keep");
        }
    }
}
#[test]
fn substitution_or_target_after_delete_refuses_finalization_and_preserves_debt() {
    for target in [false, true] {
        let f = Fixture::new();
        let data = b"abc";
        let (_, s) = f.receive(data);
        let path = s.stage().unwrap().path();
        let dest = Path::new(&s.job().destination_path);
        let mut db = f.open();
        let result = db.dispose_received_between(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&s, data, false),
            || Ok(()),
            || {
                let p = if target { dest } else { path };
                drop(new_private(p)?);
                Ok(())
            },
        );
        assert!(result.is_err());
        let pending = current(&mut db, &s);
        assert!(!pending.disposal().unwrap().completed());
        assert_eq!(pending.stage(), s.stage());
        assert!(if target { dest.exists() } else { path.exists() });
    }
}
#[test]
fn cancelled_completion_cannot_be_adopted_or_replayed() {
    let f = Fixture::new();
    let data = b"abc";
    let (_, s) = f.receive(data);
    let mut db = f.open();
    let done = db
        .dispose_received_stage(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&s, data, false),
        )
        .unwrap();
    drop(db);
    let mut db = f.open();
    assert!(
        db.dispose_received_stage(
            &key(&s),
            &f.policy,
            Arc::default(),
            approval(&s, data, false)
        )
        .is_err()
    );
    assert_eq!(encoded(&current(&mut db, &s)), encoded(&done));
}
#[test]
#[ignore = "actual received-disposal CLI; requires FERROC_TEST_BINARY"]
fn stock_cli_disposes_v4_residue_and_preserves_received_history() {
    let f = Fixture::new();
    let data = vec![0x5a; 131073];
    let (old, s) = f.receive(&data);
    let bin = std::env::var_os("FERROC_TEST_BINARY").expect("same source CLI");
    let hash: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let digest: String = s
        .job()
        .digest()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let args = vec![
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
        old.to_string(),
        "--digest".into(),
        digest,
        "--discard-received-stage".into(),
        "--expected-revision".into(),
        s.revision().to_string(),
        "--expected-file-id".into(),
        s.stage()
            .unwrap()
            .allocation()
            .unwrap()
            .file_id()
            .unwrap()
            .into(),
        "--expected-bytes".into(),
        data.len().to_string(),
        "--expected-sha256".into(),
        hash,
    ];
    let output = std::process::Command::new(&bin)
        .args(&args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(v["received"], 131073);
    assert_eq!(v["phase"], "Cancelled");
    assert_eq!(v["hasReceipt"], false);
    assert_eq!(v["recordedBytes"], 0);
    assert_eq!(v["recordedSlots"], 0);
    assert!(!s.stage().unwrap().path().exists());
    assert!(
        !std::process::Command::new(&bin)
            .args(&args)
            .output()
            .unwrap()
            .status
            .success()
    );
    println!("RECEIVED_DISPOSAL_STOCK={v}");
}
