use super::*;
use crate::{
    config::Policy,
    fleet::{
        identity::{make_directory, new_private},
        job::{JobSpec, RoutePolicy},
        protocol::device_digest,
    },
    runtime::Runtime,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, Runtime) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("private");
    make_directory(&root).unwrap();
    let db = root.join("relay.db");
    drop(new_private(&db).unwrap());
    let runtime = Runtime::new(Policy::new(vec![root.clone()], false).unwrap());
    (t, root, db, runtime)
}

fn job(path: &Path, bytes: u64) -> JobSpec {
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
        idempotency_key: "inventory-cli".into(),
    }
}

#[test]
fn clean_database_reports_no_obligation_and_no_authority() {
    let (_t, root, db, runtime) = fixture();
    let value = run(
        &runtime,
        InventoryArgs {
            db: db.clone(),
            root: vec![root.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(value["authority"], serde_json::json!(false));
    assert_eq!(value["complete"], serde_json::json!(true));
    assert_eq!(value["recordedBytes"], serde_json::json!(0));
    assert_eq!(value["obligations"], serde_json::json!([]));
}

#[test]
fn read_only_view_works_with_transfers_disabled() {
    let (_t, root, db, _runtime) = fixture();
    // Read-only recovery must not depend on transfers being enabled: a paused or
    // disabled policy still has to let an operator SEE the obligation.
    let mut policy = Policy::new(vec![root.clone()], false).unwrap();
    policy.allow_transfers = false;
    let runtime = Runtime::new(policy);
    let value = run(
        &runtime,
        InventoryArgs {
            db,
            root: vec![root],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(value["authority"], serde_json::json!(false));
    assert_eq!(value["complete"], serde_json::json!(true));
}

#[test]
fn staged_obligation_is_reported_with_its_bytes_and_phase() {
    let (_t, root, db, runtime) = fixture();
    {
        let host = runtime
            .open_fleet_host(&db, crate::fleet::inventory::InventoryLimits::default())
            .unwrap();
        host.resume().unwrap();
        host.admit(job(&root, 4096), 1000).unwrap();
        host.close().unwrap();
    }
    let value = run(
        &runtime,
        InventoryArgs {
            db: db.clone(),
            root: vec![root.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    let rows = value["obligations"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{value}");
    assert_eq!(rows[0]["hasReceipt"], serde_json::json!(false));
    assert_eq!(rows[0]["reservedBytes"], serde_json::json!(4096));
    // Closing a host that still owns an unbound reservation leaves it interrupted:
    // the row reports that durable state, not an optimistic "still queued".
    assert_eq!(rows[0]["phase"], serde_json::json!("Interrupted"));
    assert_eq!(value["authority"], serde_json::json!(false));
    assert_eq!(
        rows[0]["reconciliation"]["eligibleForAbsenceRelease"],
        serde_json::json!(false)
    );
}

#[test]
fn relative_paths_are_refused_before_any_database_access() {
    let (_t, root, db, runtime) = fixture();
    let error = run(
        &runtime,
        InventoryArgs {
            db: PathBuf::from("relay.db"),
            root: vec![root.clone()],
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("absolute"), "{error:#}");
    let error = run(
        &runtime,
        InventoryArgs {
            db,
            root: vec![PathBuf::from("private")],
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("absolute"), "{error:#}");
}
#[test]
fn recovery_draft_flags_require_all_selectors_before_database_access() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        inventory: InventoryArgs,
    }
    let (_t, root, db, runtime) = fixture();
    let digest = "0".repeat(64);
    let base = vec![
        "inventory".to_owned(),
        "--db".into(),
        db.to_string_lossy().into(),
        "--root".into(),
        root.to_string_lossy().into(),
    ];
    for tail in [
        vec!["--recovery-draft".to_owned(), digest.clone()],
        vec!["--expected-owner".into(), uuid::Uuid::new_v4().to_string()],
        vec!["--max-prefix-bytes".into(), "8".into()],
    ] {
        let mut args = base.clone();
        args.extend(tail);
        assert!(Cli::try_parse_from(args).is_err());
    }
    assert!(
        run(
            &runtime,
            InventoryArgs {
                db,
                root: vec![root],
                expected_owner: Some(uuid::Uuid::new_v4()),
                ..Default::default()
            }
        )
        .is_err()
    );
}
#[test]
fn malformed_draft_digest_and_budget_refuse_before_opening_database() {
    let (_t, root, _, runtime) = fixture();
    let missing = root.join("never-created.db");
    for digest in ["é".repeat(32), "z".repeat(64), "0".repeat(63)] {
        let error = run(
            &runtime,
            InventoryArgs {
                db: missing.clone(),
                root: vec![root.clone()],
                recovery_draft: Some(digest),
                expected_owner: Some(uuid::Uuid::new_v4()),
                expected_revision: Some(1),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("ASCII hex"));
        assert!(!missing.exists());
    }
    let error = run(
        &runtime,
        InventoryArgs {
            db: missing.clone(),
            root: vec![root],
            recovery_draft: Some("0".repeat(64)),
            expected_owner: Some(uuid::Uuid::new_v4()),
            expected_revision: Some(1),
            max_prefix_bytes: Some((1u64 << 30) + 1),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("budget"));
    assert!(!missing.exists());
}

#[test]
fn next_proposal_flags_require_explicit_lineage_and_time_without_fallback() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: InventoryArgs,
    }
    let (_t, root, db, _runtime) = fixture();
    let base = vec![
        "inventory".to_string(),
        "--db".into(),
        db.to_string_lossy().into(),
        "--root".into(),
        root.to_string_lossy().into(),
        "--recovery-draft".into(),
        "0".repeat(64),
        "--expected-owner".into(),
        uuid::Uuid::new_v4().to_string(),
        "--expected-revision".into(),
        "1".into(),
    ];
    for suffix in [
        vec!["--propose-next".to_string()],
        vec!["--next-duration-ms".into(), "300000".into()],
        vec!["--lineage-id".into(), uuid::Uuid::new_v4().to_string()],
    ] {
        let mut args = base.clone();
        args.extend(suffix);
        assert!(Cli::try_parse_from(args).is_err());
    }
}
#[test]
fn next_proposal_invalid_time_or_lineage_refuses_before_database_open() {
    let (_t, root, _db, runtime) = fixture();
    let missing = root.join("never-created-next.db");
    for (lineage, generation, issued, duration, chunk) in [
        (uuid::Uuid::nil(), 1, 100000, 300000, 65536),
        (uuid::Uuid::new_v4(), 0, 100000, 300000, 65536),
        (uuid::Uuid::new_v4(), 1, 0, 300000, 65536),
        (uuid::Uuid::new_v4(), 1, 100000, 300001, 65536),
        (uuid::Uuid::new_v4(), 1, u64::MAX, 300000, 65536),
        (uuid::Uuid::new_v4(), 1, 100000, 300000, 0),
    ] {
        let error = run(
            &runtime,
            InventoryArgs {
                db: missing.clone(),
                root: vec![root.clone()],
                recovery_draft: Some("0".repeat(64)),
                expected_owner: Some(uuid::Uuid::new_v4()),
                expected_revision: Some(1),
                propose_next: true,
                lineage_id: Some(lineage),
                generation: Some(generation),
                next_issued_at_ms: Some(issued),
                next_duration_ms: Some(duration),
                next_chunk_bytes: Some(chunk),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("next proposal"), "{error:#}");
        assert!(!missing.exists());
    }
}
