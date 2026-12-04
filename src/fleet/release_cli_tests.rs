#[test]
fn malformed_selection_is_refused_before_owner_recovery() {
    let (_t, root, db, runtime) = fixture();
    let policy = Policy::new(vec![root.clone()], false).unwrap();
    let (key, old, _) = stopped_named(&db, &policy);
    let before = {
        let f = OwnerFence::acquire(&db).unwrap();
        let mut c = f.open_connection().unwrap();
        serde_json::to_value(c.journal().unwrap().get(&key).unwrap().unwrap()).unwrap()
    };
    for digest in ["é".repeat(32), "not-hex".into()] {
        assert!(
            run(
                &runtime,
                ReleaseArgs {
                    db: db.clone(),
                    root: vec![root.clone()],
                    recover_owner: Some(old),
                    release: true,
                    digest: Some(digest),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }
    let f = OwnerFence::acquire(&db).unwrap();
    let mut c = f.open_connection().unwrap();
    assert_eq!(
        serde_json::to_value(c.journal().unwrap().get(&key).unwrap().unwrap()).unwrap(),
        before
    );
}
#[cfg(not(windows))]
#[test]
fn unsupported_discard_refuses_before_schema_or_recovery() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: ReleaseArgs,
    }
    let (_t, root, db, runtime) = fixture();
    let before = std::fs::read(&db).unwrap();
    let args = Cli::try_parse_from([
        "release",
        "--db",
        db.to_str().unwrap(),
        "--root",
        root.to_str().unwrap(),
        "--recover-owner",
        &Uuid::new_v4().to_string(),
        "--release",
        "--digest",
        &"0".repeat(64),
        "--discard-empty-stage",
        "--expected-revision",
        "1",
        "--expected-file-id",
        "win-00000000-0000000000000001",
    ])
    .unwrap();
    let error = run(&runtime, args.args).unwrap_err();
    assert!(error.to_string().contains("only on Windows"));
    assert_eq!(std::fs::read(&db).unwrap(), before);
}

#[test]
fn content_flags_are_separate_and_fail_before_database_initialization() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: ReleaseArgs,
    }
    let (_t, root, db, runtime) = fixture();
    let raw = std::fs::read(&db).unwrap();
    let base = vec![
        "release".to_string(),
        "--db".into(),
        db.display().to_string(),
        "--root".into(),
        root.display().to_string(),
        "--recover-owner".into(),
        Uuid::new_v4().to_string(),
        "--release".into(),
        "--digest".into(),
        "0".repeat(64),
        "--expected-revision".into(),
        "1".into(),
        "--expected-file-id".into(),
        "win-00000000-0000000000000001".into(),
    ];
    for flags in [
        vec!["--discard-stage"],
        vec!["--expected-bytes", "3"],
        vec![
            "--discard-stage",
            "--discard-empty-stage",
            "--expected-bytes",
            "3",
            "--expected-sha256",
            "00",
        ],
    ] {
        let mut argv = base.clone();
        argv.extend(flags.into_iter().map(str::to_owned));
        assert!(Cli::try_parse_from(argv).is_err());
    }
    for (bytes, sha) in [
        ("0", "0".repeat(64)),
        ("1073741825", "0".repeat(64)),
        ("3", "é".repeat(32)),
    ] {
        let mut argv = base.clone();
        argv.extend([
            "--discard-stage".into(),
            "--expected-bytes".into(),
            bytes.into(),
            "--expected-sha256".into(),
            sha,
        ]);
        let cli = Cli::try_parse_from(argv).unwrap();
        assert!(run(&runtime, cli.args).is_err());
        assert_eq!(std::fs::read(&db).unwrap(), raw);
    }
}

#[test]
fn received_disposal_flags_require_exact_intent_for_missing_object() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: ReleaseArgs,
    }
    let base = [
        "release",
        "--db",
        "db",
        "--root",
        "root",
        "--release",
        "--recover-owner",
        "11111111-1111-1111-1111-111111111111",
        "--digest",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "--expected-revision",
        "1",
        "--expected-file-id",
        "win-00000000-0000000000000001",
        "--expected-bytes",
        "0",
        "--expected-sha256",
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    ];
    let mut args = base.to_vec();
    args.push("--discard-received-stage");
    assert!(Cli::try_parse_from(&args).is_ok());
    args.push("--discard-stage");
    assert!(Cli::try_parse_from(&args).is_err());
    let mut args = base.to_vec();
    args.push("--confirm-disposal-absence");
    assert!(Cli::try_parse_from(&args).is_err());
    args.extend(["--disposal-intent", "22222222-2222-2222-2222-222222222222"]);
    assert!(Cli::try_parse_from(&args).is_ok());
}

use super::*;
use crate::config::Policy;
use crate::fleet::{
    fence::OwnerFence,
    identity::{make_directory, new_private},
    inventory::InventoryLimits,
    job::{JobSpec, RoutePolicy},
    journal::Snapshot,
    protocol::device_digest,
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, Runtime) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("private");
    make_directory(&root).unwrap();
    let db = root.join("relay.db");
    drop(new_private(&db).unwrap());
    let runtime = Runtime::new(Policy::new(vec![root.clone()], false).unwrap());
    (t, root, db, runtime)
}

fn spec(path: &Path, bytes: u64) -> JobSpec {
    JobSpec {
        version: crate::fleet::job::JOB_VERSION,
        fleet_id: uuid::Uuid::from_bytes([1; 16]),
        source_device: device_digest("source-A").unwrap(),
        target_device: device_digest("target-B").unwrap(),
        transfer_id: uuid::Uuid::from_bytes([5; 16]),
        file_id: uuid::Uuid::from_bytes([6; 16]),
        source_path: path.join("source.bin").to_str().unwrap().into(),
        destination_path: path.join("target.bin").to_str().unwrap().into(),
        bytes_total: bytes,
        sha256: Sha256::digest(b"abc").into(),
        overwrite: false,
        pre_image_sha256: None,
        route: RoutePolicy::RelayOnly,
        deadline_ms: 60_100,
        idempotency_key: "release-cli".into(),
    }
}

/// A NAMED stage belonging to an owner that is now stopped, so the object can be
/// checked by path (an anonymous stage could never be).
fn stopped_named(db: &Path, policy: &Policy) -> (JobKey, uuid::Uuid, PathBuf) {
    let fence = OwnerFence::acquire(db).unwrap();
    let stopped = fence.owner();
    let mut connection = fence.open_connection().unwrap();
    let job = spec(db.parent().unwrap(), 4096);
    let key = JobKey::from_job(&job);
    let (_, snapshot) = connection.journal().unwrap().admit(job, 200).unwrap();
    let staged: Snapshot = connection
        .reserve_stage(
            &key,
            snapshot.revision(),
            policy,
            Arc::default(),
            InventoryLimits::default(),
        )
        .unwrap();
    let path = staged.stage().unwrap().path().to_path_buf();
    drop(connection);
    drop(fence);
    (key, stopped, path)
}

#[test]
fn absent_named_stage_is_released_after_owner_takeover() {
    let (_t, root, db, runtime) = fixture();
    let policy = Policy::new(vec![root.clone()], false).unwrap();
    let (_key, stopped, stage_path) = stopped_named(&db, &policy);
    // The reservation committed but its object was never created (the two-step
    // contract allows exactly that after a crash), so the path is ABSENT.
    assert!(!stage_path.exists());
    let (digest, _) = report_digest(&runtime, &db);
    // Takeover AND release happen in ONE process: the eligibility proof binds the
    // owning fence instance, so a fingerprint from an earlier run can never match.
    let released = run(
        &runtime,
        ReleaseArgs {
            db: db.clone(),
            root: vec![root.clone()],
            recover_owner: Some(stopped),
            release: true,
            digest: Some(digest),
            fingerprint: None,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(released["authority"], serde_json::json!(false));
    assert_eq!(
        released["released"]["stagePresent"],
        serde_json::json!(false)
    );
    assert_eq!(released["recordedBytes"], serde_json::json!(0));
    assert_eq!(released["recordedSlots"], serde_json::json!(0));
    assert_eq!(released["complete"], serde_json::json!(true));
}

fn report_digest(runtime: &Runtime, db: &Path) -> (String, String) {
    let host = runtime
        .open_fleet_host(db, InventoryLimits::default())
        .unwrap();
    let row = host.obligations().unwrap().pop().unwrap();
    let digest = hex(&row.job().digest().unwrap());
    let report = host
        .inspect_allocation(&JobKey::from_job(row.job()))
        .unwrap();
    (digest, hex(&report.fingerprint()))
}

#[test]
fn wrong_fingerprint_is_refused_before_any_release() {
    let (_t, root, db, runtime) = fixture();
    let policy = Policy::new(vec![root.clone()], false).unwrap();
    let (_key, stopped, _stage_path) = stopped_named(&db, &policy);
    let (digest, _) = report_digest(&runtime, &db);
    let error = run(
        &runtime,
        ReleaseArgs {
            db: db.clone(),
            root: vec![root.clone()],
            recover_owner: Some(stopped),
            release: true,
            digest: Some(digest),
            fingerprint: Some("00".repeat(32)),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        format!("{error:#}").contains("does not match this process"),
        "{error:#}"
    );
    // Nothing was released: the obligation is still recorded.
    let host = runtime
        .open_fleet_host(&db, InventoryLimits::default())
        .unwrap();
    assert_eq!(host.inventory().unwrap().recorded_usage(), (4096, 1));
}

#[test]
fn present_object_is_never_released() {
    let (_t, root, db, runtime) = fixture();
    let policy = Policy::new(vec![root.clone()], false).unwrap();
    let (_key, stopped, stage_path) = stopped_named(&db, &policy);
    // A real object sits at the recorded path: it must never be retired as absent.
    std::fs::write(&stage_path, b"still-here").unwrap();
    run(
        &runtime,
        ReleaseArgs {
            db: db.clone(),
            root: vec![root.clone()],
            recover_owner: Some(stopped),
            release: false,
            digest: None,
            fingerprint: None,
            ..Default::default()
        },
    )
    .unwrap();
    let (digest, fingerprint) = report_digest(&runtime, &db);
    let error = run(
        &runtime,
        ReleaseArgs {
            db: db.clone(),
            root: vec![root.clone()],
            recover_owner: None,
            release: true,
            digest: Some(digest),
            fingerprint: Some(fingerprint),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("not eligible"), "{error:#}");
    let host = runtime
        .open_fleet_host(&db, InventoryLimits::default())
        .unwrap();
    assert_eq!(host.inventory().unwrap().recorded_usage(), (4096, 1));
}
