use super::*;
use crate::{
    config::Policy,
    fleet::{
        identity::{make_directory, new_private},
        job::{JOB_VERSION, RoutePolicy},
        protocol::{Binding, device_digest},
        source_task_journal::{SourceRecoveryInput, SourceTaskJournal},
    },
    runtime::Runtime,
};
use sha2::{Digest, Sha256};
use std::{io::Write, path::Path};

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, Uuid, Runtime) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("private");
    make_directory(&root).unwrap();
    let db = root.join("source.db");
    drop(new_private(&db).unwrap());
    let old = JobSpec {
        version: JOB_VERSION,
        fleet_id: Uuid::new_v4(),
        source_device: device_digest("source-A").unwrap(),
        target_device: device_digest("target-B").unwrap(),
        transfer_id: Uuid::new_v4(),
        file_id: Uuid::new_v4(),
        source_path: root.join("never-read-source.bin").to_str().unwrap().into(),
        destination_path: root.join("never-read-target.bin").to_str().unwrap().into(),
        bytes_total: 8,
        sha256: Sha256::digest(b"abcdefgh").into(),
        overwrite: false,
        pre_image_sha256: None,
        route: RoutePolicy::RelayOnly,
        deadline_ms: 1000000,
        idempotency_key: "old-job".into(),
    };
    let mut current = old.clone();
    current.transfer_id = Uuid::new_v4();
    current.file_id = Uuid::new_v4();
    current.idempotency_key = "current-job".into();
    let lineage = Uuid::new_v4();
    let history = SourceRecoveryInput {
        lineage_id: lineage,
        generation: 1,
        old_job_digest: old.digest().unwrap(),
        old_transfer_id: old.transfer_id,
        old_file_id: old.file_id,
        old_idempotency_key: old.idempotency_key,
        new_job_digest: current.digest().unwrap(),
        new_transfer_id: current.transfer_id,
        new_file_id: current.file_id,
        new_idempotency_key: current.idempotency_key.clone(),
        checkpoint_bytes: 2,
        checkpoint_sha256: Sha256::digest(b"ab").into(),
        condition_digest: [7; 32],
    };
    let journal = SourceTaskJournal::open(&db).unwrap();
    journal.begin_recovery(&history).unwrap();
    drop(journal);
    let binding = Binding {
        fleet_id: current.fleet_id,
        source_device: current.source_device,
        target_device: current.target_device,
        source_session: Uuid::new_v4(),
        target_session: Uuid::new_v4(),
        transfer_id: current.transfer_id,
        file_id: current.file_id,
        authorization_id: Uuid::new_v4(),
        key_epoch: Uuid::new_v4(),
    };
    let grant_digest = [9u8; 32];
    let input = json!({"version":1,"oldJob":current,"checkpoint":{"version":1,"bytes":4,"sha256":<[u8;32]>::from(Sha256::digest(b"abcd")),"job_digest":current.digest().unwrap(),"grant_digest":grant_digest,"binding":binding,"revision":2}});
    let selection = root.join("selection.json");
    new_private(&selection)
        .unwrap()
        .write_all(&serde_json::to_vec(&input).unwrap())
        .unwrap();
    let mut policy = Policy::new(vec![root], false).unwrap();
    policy.allow_transfers = false;
    (t, db, selection, lineage, Runtime::new(policy))
}
fn args(db: &Path, selection: &Path, lineage: Uuid) -> SourceHistoryArgs {
    SourceHistoryArgs {
        db: db.into(),
        selection: Some(selection.into()),
        proposal: None,
        bootstrap: false,
        lineage_id: lineage,
        max_generations: 64,
    }
}
#[test]
fn cli_returns_only_local_historical_next_generation_with_transfers_disabled() {
    let (_t, db, input, lineage, runtime) = fixture();
    let bytes = std::fs::read(&db).unwrap();
    let value = run(&runtime, args(&db, &input, lineage)).unwrap();
    for field in [
        "authority",
        "schemaMigrationPerformed",
        "sourceGenerationConsumed",
        "targetCheckpointVerified",
        "sourceFileObserved",
        "processStoppedAuthority",
    ] {
        assert_eq!(value[field], false);
    }
    assert_eq!(value["observationScope"], "localSourceRecoveryHistory");
    assert_eq!(value["remoteAckDelivery"], "unknown");
    assert_eq!(value["selection"]["nextGeneration"], 2);
    assert_eq!(value["selection"]["observedPhase"], "started");
    assert_eq!(std::fs::read(&db).unwrap(), bytes);
    assert!(!db.parent().unwrap().join("never-read-source.bin").exists());
    assert!(!db.parent().unwrap().join("never-read-target.bin").exists());
}
#[test]
fn cli_rejects_relative_outside_and_invalid_budget_before_any_state_change() {
    let (_t, db, input, lineage, runtime) = fixture();
    let before = std::fs::read(&db).unwrap();
    assert!(run(&runtime, args(Path::new("source.db"), &input, lineage)).is_err());
    let mut bad = args(&db, &input, lineage);
    bad.max_generations = 0;
    assert!(run(&runtime, bad).is_err());
    let mut bad = args(&db, &input, Uuid::nil());
    bad.max_generations = 1025;
    assert!(run(&runtime, bad).is_err());
    let outside = tempfile::tempdir().unwrap();
    assert!(
        run(
            &runtime,
            args(&outside.path().join("source.db"), &input, lineage)
        )
        .is_err()
    );
    assert!(!outside.path().join("source.db").exists());
    assert_eq!(std::fs::read(&db).unwrap(), before);
}
#[test]
fn cli_rejects_oversized_unknown_or_bad_checkpoint_descriptions_without_trust() {
    let (_t, db, input, lineage, runtime) = fixture();
    let original = std::fs::read(&input).unwrap();
    let before = std::fs::read(&db).unwrap();
    for which in 0..5 {
        let mut value: Value = serde_json::from_slice(&original).unwrap();
        match which {
            0 => value["version"] = json!(9),
            1 => value["checkpoint"]["version"] = json!(99),
            2 => value["authority"] = json!(true),
            3 => {
                value["oldJob"]["sourcePath"] =
                    json!(db.parent().unwrap().join("different.bin").to_str().unwrap())
            }
            _ => {}
        };
        std::fs::write(
            &input,
            if which == 4 {
                vec![b' '; 32769]
            } else {
                serde_json::to_vec(&value).unwrap()
            },
        )
        .unwrap();
        assert!(run(&runtime, args(&db, &input, lineage)).is_err());
        assert_eq!(std::fs::read(&db).unwrap(), before);
    }
}
#[test]
fn cli_keeps_native_link_rejection_for_database_and_description_paths() {
    let (_t, db, input, lineage, runtime) = fixture();
    let before = std::fs::read(&db).unwrap();
    let linked = input.with_extension("linked");
    std::fs::hard_link(&input, &linked).unwrap();
    assert!(run(&runtime, args(&db, &linked, lineage)).is_err());
    #[cfg(unix)]
    {
        let (_t, db, input, lineage, runtime) = fixture();
        let alias = db.with_extension("symlink");
        std::os::unix::fs::symlink(&db, &alias).unwrap();
        assert!(run(&runtime, args(&alias, &input, lineage)).is_err());
    }
    assert_eq!(std::fs::read(&db).unwrap(), before);
}
