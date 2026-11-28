use super::*;
use crate::fleet::transfer_tasks::{TaskFailure, TaskObservationScope, TaskPhase, TaskSnapshot};
use rusqlite::Connection;
use tempfile::tempdir;
use uuid::Uuid;

fn db_fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let root = tempdir().unwrap();
    let dir = root.path().join("private");
    crate::fleet::identity::make_directory(&dir).unwrap();
    let path = dir.join("source-tasks.db");
    drop(crate::fleet::identity::new_private(&path).unwrap());
    drop(Connection::open(&path).unwrap());
    (root, path)
}

fn snapshot(id: Uuid) -> TaskSnapshot {
    TaskSnapshot {
        id,
        observation_scope: TaskObservationScope::CurrentRuntime,
        transfer_id: Uuid::new_v4(),
        file_id: Uuid::new_v4(),
        phase: TaskPhase::Queued,
        planned_bytes: 3,
        encoded_bytes: None,
        peer_reported_coverage_bytes: None,
        peer_reported_committed_bytes: None,
        peer_observation: None,
        failure: None,
        remote_cleanup_confirmed: false,
        source_history: None,
    }
}

#[test]
fn source_history_round_trips_and_reopens_under_the_same_fence() {
    let (_root, path) = db_fixture();
    let task_id = Uuid::new_v4();
    let digest = [7u8; 32];
    let first = snapshot(task_id);
    let transfer_id = first.transfer_id;
    let file_id = first.file_id;
    let journal = SourceTaskJournal::open(&path).unwrap();
    journal.record(&first, digest).unwrap();

    let mut terminal = first.clone();
    terminal.phase = TaskPhase::Interrupted;
    terminal.failure = Some(TaskFailure::LocalStop);
    terminal.encoded_bytes = Some(3);
    journal.record(&terminal, digest).unwrap();
    let history = journal.get(task_id).unwrap().unwrap();
    assert_eq!(history.transfer_id, transfer_id);
    assert_eq!(history.file_id, file_id);
    assert_eq!(history.job_digest, digest);
    assert_eq!(history.phase, TaskPhase::Interrupted);
    assert_eq!(history.revision, 2);
    assert_eq!(history.remote_ack_delivery, RemoteAckDelivery::Unknown);
    assert!(
        serde_json::to_value(&history)
            .unwrap()
            .get("observationScope")
            .is_none()
    );
    assert_eq!(
        journal.get_by_job(transfer_id, file_id).unwrap().unwrap(),
        history
    );
    assert!(
        journal
            .get_by_job(Uuid::new_v4(), file_id)
            .unwrap()
            .is_none()
    );
    let mut duplicate = first.clone();
    duplicate.id = Uuid::new_v4();
    journal.record(&duplicate, digest).unwrap();
    assert!(journal.get_by_job(transfer_id, file_id).is_err());
    drop(journal);

    let reopened = SourceTaskJournal::open(&path).unwrap();
    let persisted = reopened.get(task_id).unwrap().unwrap();
    assert_eq!(persisted, history);
    assert!(reopened.get(Uuid::new_v4()).unwrap().is_none());
}

#[test]
fn oversized_or_tampered_history_is_rejected_without_forgiving_state() {
    let (_root, path) = db_fixture();
    let task_id = Uuid::new_v4();
    let journal = SourceTaskJournal::open(&path).unwrap();
    journal.record(&snapshot(task_id), [9u8; 32]).unwrap();
    drop(journal);

    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE ferroc_source_tasks_v1 SET body_sha256=?1 WHERE task_id=?2",
            rusqlite::params![[0u8; 32].as_slice(), task_id.as_bytes().as_slice()],
        )
        .unwrap();
    drop(connection);

    let reopened = SourceTaskJournal::open(&path).unwrap();
    assert!(reopened.get(task_id).is_err());
}

fn recovery_input(lineage_id: Uuid, generation: u64) -> SourceRecoveryInput {
    SourceRecoveryInput {
        lineage_id,
        generation,
        old_job_digest: [generation as u8; 32],
        old_transfer_id: Uuid::from_u128(1_000 + generation as u128 - 1),
        old_file_id: Uuid::from_u128(2_000 + generation as u128 - 1),
        old_idempotency_key: format!("recovery-job-{}", generation - 1),
        new_job_digest: [generation as u8 + 10; 32],
        new_transfer_id: Uuid::from_u128(1_000 + generation as u128),
        new_file_id: Uuid::from_u128(2_000 + generation as u128),
        new_idempotency_key: format!("recovery-job-{}", generation),
        checkpoint_bytes: generation * 4,
        checkpoint_sha256: [generation as u8 + 20; 32],
        condition_digest: [generation as u8 + 30; 32],
    }
}

#[test]
fn remote_history_report_is_idempotent_fenced_and_readable_after_reopen() {
    let (_root, path) = db_fixture();
    let request_id = Uuid::new_v4();
    let transfer_id = Uuid::new_v4();
    let file_id = Uuid::new_v4();
    let fleet_id = Uuid::new_v4();
    let job_digest = [7u8; 32];
    let report: SourceRemoteHistoryReport = serde_json::from_value(serde_json::json!({
        "version": 1,
        "requestId": request_id,
        "wireRequestId": Uuid::new_v4(),
        "sourceScope": Uuid::new_v4(),
        "targetScope": Uuid::new_v4(),
        "transferId": transfer_id,
        "fileId": file_id,
        "jobKey": {
            "fleet": fleet_id,
            "transfer": transfer_id,
            "file": file_id
        },
        "jobDigest": job_digest,
        "targetHistory": {
            "jobKey": {
                "fleet": fleet_id,
                "transfer": transfer_id,
                "file": file_id
            },
            "jobDigest": job_digest,
            "phase": "commitUnknown",
            "targetSettledLocally": true,
            "receipt": {
                "receiptId": Uuid::new_v4(),
                "size": 3,
                "sha256": vec![8u8; 32],
                "parentDurability": "unsupported"
            },
            "remoteAckDelivery": "unknown"
        },
        "resultDigest": vec![9u8; 32],
        "revision": 1
    }))
    .unwrap();
    let journal = SourceTaskJournal::open(&path).unwrap();
    assert_eq!(
        journal.record_remote_history_report(&report).unwrap(),
        report
    );
    assert_eq!(
        journal.record_remote_history_report(&report).unwrap(),
        report
    );
    assert_eq!(
        journal.get_remote_history_report(request_id).unwrap(),
        Some(report.clone())
    );
    assert_eq!(
        journal
            .get_remote_history_by_job(transfer_id, file_id)
            .unwrap(),
        vec![report.clone()]
    );

    let mut conflicting = report.clone();
    conflicting.result_digest[0] ^= 1;
    assert!(journal.record_remote_history_report(&conflicting).is_err());
    drop(journal);

    let reopened = SourceTaskJournal::open(&path).unwrap();
    assert_eq!(
        reopened.get_remote_history_report(request_id).unwrap(),
        Some(report)
    );
    assert_eq!(
        reopened
            .get_remote_history_by_job(transfer_id, file_id)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn recovery_lineage_requires_contiguous_generations_and_terminal_cas() {
    let (_root, path) = db_fixture();
    let journal = SourceTaskJournal::open(&path).unwrap();
    let lineage = Uuid::new_v4();
    let first = recovery_input(lineage, 1);
    let started = journal.begin_recovery(&first).unwrap();
    assert_eq!(started.phase, SourceRecoveryPhase::Started);
    assert_eq!(started.revision, 1);
    assert!(journal.begin_recovery(&first).is_err());

    let interrupted = journal
        .finish_recovery(&first, SourceRecoveryPhase::Interrupted)
        .unwrap();
    assert_eq!(interrupted.revision, 2);
    assert_eq!(
        journal.get_recovery(lineage, 1).unwrap().unwrap(),
        interrupted
    );
    assert!(
        journal
            .finish_recovery(&first, SourceRecoveryPhase::PeerReportedCompleted)
            .is_err()
    );

    let skipped = recovery_input(lineage, 3);
    assert!(journal.begin_recovery(&skipped).is_err());

    let mut reused_identity = recovery_input(lineage, 2);
    reused_identity.old_job_digest = first.new_job_digest;
    reused_identity.old_transfer_id = first.new_transfer_id;
    reused_identity.old_file_id = first.new_file_id;
    reused_identity.old_idempotency_key = first.new_idempotency_key.clone();
    reused_identity.new_job_digest = [99u8; 32];
    reused_identity.new_transfer_id = first.new_transfer_id;
    reused_identity.new_file_id = first.new_file_id;
    reused_identity.new_idempotency_key = first.new_idempotency_key.clone();
    assert!(journal.begin_recovery(&reused_identity).is_err());

    let mut second = recovery_input(lineage, 2);
    second.old_job_digest = first.new_job_digest;
    second.old_transfer_id = first.new_transfer_id;
    second.old_file_id = first.new_file_id;
    second.old_idempotency_key = first.new_idempotency_key.clone();
    second.checkpoint_bytes = first.checkpoint_bytes;
    second.checkpoint_sha256 = first.checkpoint_sha256;
    let started_second = journal.begin_recovery(&second).unwrap();
    assert_eq!(started_second.phase, SourceRecoveryPhase::Started);
    let completed = journal
        .finish_recovery(&second, SourceRecoveryPhase::PeerReportedCompleted)
        .unwrap();
    assert_eq!(completed.revision, 2);
    drop(journal);

    let reopened = SourceTaskJournal::open(&path).unwrap();
    assert_eq!(
        reopened.get_recovery(lineage, 2).unwrap().unwrap().phase,
        SourceRecoveryPhase::PeerReportedCompleted
    );
}

#[test]
fn recovery_preflight_is_readonly_and_never_forks_behind_tail() {
    let (_root, path) = db_fixture();
    let journal = SourceTaskJournal::open(&path).unwrap();
    let lineage = Uuid::new_v4();
    let first = recovery_input(lineage, 1);
    journal.check_recovery_start(&first).unwrap();
    assert!(journal.get_recovery(lineage, 1).unwrap().is_none());
    let first_row = journal.begin_recovery(&first).unwrap();
    let mut second = recovery_input(lineage, 2);
    second.old_job_digest = first.new_job_digest;
    second.old_transfer_id = first.new_transfer_id;
    second.old_file_id = first.new_file_id;
    second.old_idempotency_key = first.new_idempotency_key.clone();
    journal.check_recovery_start(&second).unwrap();
    assert_eq!(
        journal.get_recovery(lineage, 1).unwrap().unwrap(),
        first_row
    );
    assert!(journal.get_recovery(lineage, 2).unwrap().is_none());
    let mut changed_prefix = second.clone();
    changed_prefix.checkpoint_bytes = first.checkpoint_bytes;
    assert!(journal.check_recovery_start(&changed_prefix).is_err());
    let mut too_large = second.clone();
    too_large.generation = i64::MAX as u64 + 1;
    assert!(journal.check_recovery_start(&too_large).is_err());
    assert_eq!(
        journal.get_recovery(lineage, 1).unwrap().unwrap(),
        first_row
    );
    journal.begin_recovery(&second).unwrap();
    let tail = journal
        .finish_recovery(&second, SourceRecoveryPhase::Interrupted)
        .unwrap();
    drop(journal);
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.execute(
            "DELETE FROM ferroc_source_recoveries_v1 WHERE lineage_id=?1 AND generation=1",
            [lineage.as_bytes().as_slice()]
        )
        .unwrap(),
        1
    );
    drop(db);
    let reopened = SourceTaskJournal::open(&path).unwrap();
    assert!(reopened.check_recovery_start(&first).is_err());
    assert!(reopened.begin_recovery(&first).is_err());
    assert!(reopened.get_recovery(lineage, 1).unwrap().is_none());
    assert_eq!(reopened.get_recovery(lineage, 2).unwrap().unwrap(), tail);
}

#[test]
fn recovery_generation_after_unfinished_start_is_atomically_handed_off() {
    let (_root, path) = db_fixture();
    let journal = SourceTaskJournal::open(&path).unwrap();
    let lineage = Uuid::new_v4();
    let first = recovery_input(lineage, 1);
    journal.begin_recovery(&first).unwrap();

    let mut second = recovery_input(lineage, 2);
    second.old_job_digest = first.new_job_digest;
    second.old_transfer_id = first.new_transfer_id;
    second.old_file_id = first.new_file_id;
    second.old_idempotency_key = first.new_idempotency_key.clone();
    second.checkpoint_bytes = first.checkpoint_bytes;
    second.checkpoint_sha256 = first.checkpoint_sha256;
    journal.begin_recovery(&second).unwrap();

    let previous = journal.get_recovery(lineage, 1).unwrap().unwrap();
    assert_eq!(previous.phase, SourceRecoveryPhase::Interrupted);
    assert_eq!(previous.revision, 2);
    assert_eq!(
        journal.get_recovery(lineage, 2).unwrap().unwrap().phase,
        SourceRecoveryPhase::Started
    );
    journal
        .finish_recovery(&second, SourceRecoveryPhase::Interrupted)
        .unwrap();
}

#[test]
fn recovery_lineage_tampering_is_not_read_as_a_new_generation() {
    let (_root, path) = db_fixture();
    let journal = SourceTaskJournal::open(&path).unwrap();
    let lineage = Uuid::new_v4();
    let input = recovery_input(lineage, 1);
    journal.begin_recovery(&input).unwrap();
    drop(journal);

    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute(
            "UPDATE ferroc_source_recoveries_v1 SET body_sha256=?1 WHERE lineage_id=?2 AND generation=1",
            rusqlite::params![[0u8; 32].as_slice(), lineage.as_bytes().as_slice()],
        )
        .unwrap();
    drop(connection);

    let reopened = SourceTaskJournal::open(&path).unwrap();
    assert!(reopened.get_recovery(lineage, 1).is_err());
    assert!(
        reopened
            .begin_recovery(&recovery_input(lineage, 2))
            .is_err()
    );
}

fn selection_request(head: &SourceRecoveryInput) -> SourceRecoverySelectionRequest {
    SourceRecoverySelectionRequest {
        lineage_id: head.lineage_id,
        job_digest: head.new_job_digest,
        transfer_id: head.new_transfer_id,
        file_id: head.new_file_id,
        idempotency_key: head.new_idempotency_key.clone(),
        checkpoint_bytes: head.checkpoint_bytes,
        checkpoint_sha256: head.checkpoint_sha256,
        max_generations: 64,
    }
}
fn source_sql(path: &std::path::Path) -> String {
    let db = Connection::open(path).unwrap();
    let mut q=db.prepare("SELECT hex(lineage_id),generation,revision,hex(body),hex(body_sha256) FROM ferroc_source_recoveries_v1 ORDER BY lineage_id,generation").unwrap();
    let rows: Vec<(String, i64, i64, String, String)> = q
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    format!(
        "{:?}|{:?}",
        db.query_row(
            "SELECT schema_version FROM ferroc_source_task_meta_v1 WHERE id=1",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        rows
    )
}
#[test]
fn selection_reads_started_without_handoff_and_sqlite_connection_is_really_readonly() {
    let (_t, path) = db_fixture();
    let first = recovery_input(Uuid::new_v4(), 1);
    let j = SourceTaskJournal::open(&path).unwrap();
    j.begin_recovery(&first).unwrap();
    drop(j);
    let before = source_sql(&path);
    let bytes = std::fs::read(&path).unwrap();
    for _ in 0..2 {
        let selected =
            select_existing_recovery_generation(&path, &selection_request(&first)).unwrap();
        assert_eq!(selected.next_generation, 2);
        assert_eq!(selected.observed_phase, SourceRecoveryPhase::Started);
        assert_eq!(selected.observed_revision, 1);
        assert_eq!(selected.history_rows, 1);
    }
    assert_eq!(source_sql(&path), before);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let db = OwnerFence::acquire(&path)
        .unwrap()
        .open_observation_connection()
        .unwrap();
    assert_eq!(
        db.connection
            .query_row("PRAGMA query_only", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(
        db.connection
            .execute("DELETE FROM ferroc_source_recoveries_v1", [])
            .is_err()
    );
}
#[test]
fn selection_uses_contiguous_head_and_never_bootstraps_or_skips_budget() {
    let (_t, path) = db_fixture();
    let j = SourceTaskJournal::open(&path).unwrap();
    let first = recovery_input(Uuid::new_v4(), 1);
    j.begin_recovery(&first).unwrap();
    let mut second = recovery_input(first.lineage_id, 2);
    second.old_job_digest = first.new_job_digest;
    second.old_transfer_id = first.new_transfer_id;
    second.old_file_id = first.new_file_id;
    second.old_idempotency_key = first.new_idempotency_key.clone();
    j.begin_recovery(&second).unwrap();
    drop(j);
    let before = source_sql(&path);
    let mut request = selection_request(&second);
    let selected = select_existing_recovery_generation(&path, &request).unwrap();
    assert_eq!(selected.next_generation, 3);
    assert_eq!(selected.history_rows, 2);
    request.max_generations = 1;
    assert!(select_existing_recovery_generation(&path, &request).is_err());
    request.max_generations = 1025;
    assert!(select_existing_recovery_generation(&path, &request).is_err());
    request.max_generations = 64;
    request.lineage_id = Uuid::new_v4();
    assert!(select_existing_recovery_generation(&path, &request).is_err());
    assert_eq!(source_sql(&path), before);
}
#[test]
fn selection_refuses_wrong_job_and_regressed_or_changed_prefix_without_writes() {
    let (_t, path) = db_fixture();
    let first = recovery_input(Uuid::new_v4(), 1);
    let j = SourceTaskJournal::open(&path).unwrap();
    j.begin_recovery(&first).unwrap();
    drop(j);
    let before = source_sql(&path);
    for which in 0..5 {
        let mut r = selection_request(&first);
        match which {
            0 => r.job_digest[0] ^= 1,
            1 => r.transfer_id = Uuid::new_v4(),
            2 => r.idempotency_key.push_str("-wrong"),
            3 => r.checkpoint_bytes -= 1,
            _ => r.checkpoint_sha256[0] ^= 1,
        };
        assert!(select_existing_recovery_generation(&path, &r).is_err());
        assert_eq!(source_sql(&path), before);
    }
}
#[test]
fn selection_never_extends_a_peer_reported_completed_lineage() {
    let (_t, path) = db_fixture();
    let first = recovery_input(Uuid::new_v4(), 1);
    let j = SourceTaskJournal::open(&path).unwrap();
    j.begin_recovery(&first).unwrap();
    j.finish_recovery(&first, SourceRecoveryPhase::PeerReportedCompleted)
        .unwrap();
    drop(j);
    let before = source_sql(&path);
    let error = select_existing_recovery_generation(&path, &selection_request(&first)).unwrap_err();
    assert!(format!("{error:#}").contains("already completed"));
    assert_eq!(source_sql(&path), before);
}
#[test]
fn selection_refuses_corrupt_checksum_revision_and_oversized_body() {
    for which in 0..3 {
        let (_t, path) = db_fixture();
        let first = recovery_input(Uuid::new_v4(), 1);
        let j = SourceTaskJournal::open(&path).unwrap();
        j.begin_recovery(&first).unwrap();
        drop(j);
        let db = Connection::open(&path).unwrap();
        match which {
            0 => {
                db.execute(
                    "UPDATE ferroc_source_recoveries_v1 SET body_sha256=?1",
                    [[0u8; 32].as_slice()],
                )
                .unwrap();
            }
            1 => {
                db.execute("UPDATE ferroc_source_recoveries_v1 SET revision=99", [])
                    .unwrap();
            }
            _ => {
                let large = vec![b' '; MAX_BODY_BYTES + 1];
                let digest = Sha256::digest(&large);
                db.execute(
                    "UPDATE ferroc_source_recoveries_v1 SET body=?1,body_sha256=?2",
                    rusqlite::params![large, digest.as_slice()],
                )
                .unwrap();
            }
        }
        drop(db);
        let before = source_sql(&path);
        assert!(select_existing_recovery_generation(&path, &selection_request(&first)).is_err());
        assert_eq!(source_sql(&path), before);
    }
}
#[test]
fn selection_rejects_missing_ancestor_and_illegal_predecessor_phase() {
    for gap in [true, false] {
        let (_t, path) = db_fixture();
        let first = recovery_input(Uuid::new_v4(), 1);
        let mut second = recovery_input(first.lineage_id, 2);
        second.old_job_digest = first.new_job_digest;
        second.old_transfer_id = first.new_transfer_id;
        second.old_file_id = first.new_file_id;
        second.old_idempotency_key = first.new_idempotency_key.clone();
        let j = SourceTaskJournal::open(&path).unwrap();
        j.begin_recovery(&first).unwrap();
        j.begin_recovery(&second).unwrap();
        let mut ancestor = j.get_recovery(first.lineage_id, 1).unwrap().unwrap();
        drop(j);
        let db = Connection::open(&path).unwrap();
        if gap {
            db.execute(
                "DELETE FROM ferroc_source_recoveries_v1 WHERE generation=1",
                [],
            )
            .unwrap();
        } else {
            ancestor.phase = SourceRecoveryPhase::Started;
            let body = serde_json::to_vec(&ancestor).unwrap();
            let hash = Sha256::digest(&body);
            db.execute(
                "UPDATE ferroc_source_recoveries_v1 SET body=?1,body_sha256=?2 WHERE generation=1",
                rusqlite::params![body, hash.as_slice()],
            )
            .unwrap();
        }
        drop(db);
        let before = source_sql(&path);
        assert!(select_existing_recovery_generation(&path, &selection_request(&second)).is_err());
        assert_eq!(source_sql(&path), before);
    }
}
#[test]
fn selection_does_not_initialize_or_upgrade_empty_or_other_schema() {
    let (_t, path) = db_fixture();
    let r = selection_request(&recovery_input(Uuid::new_v4(), 1));
    let bytes = std::fs::read(&path).unwrap();
    assert!(select_existing_recovery_generation(&path, &r).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    for version in [1, 3] {
        let (_t, path) = db_fixture();
        let j = SourceTaskJournal::open(&path).unwrap();
        drop(j);
        let db = Connection::open(&path).unwrap();
        db.execute(
            "UPDATE ferroc_source_task_meta_v1 SET schema_version=?1",
            [version],
        )
        .unwrap();
        drop(db);
        let bytes = std::fs::read(&path).unwrap();
        assert!(select_existing_recovery_generation(&path, &r).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}
#[test]
fn selection_fence_busy_refuses_and_reading_never_switches_delete_mode_to_wal() {
    let (_t, path) = db_fixture();
    let first = recovery_input(Uuid::new_v4(), 1);
    let j = SourceTaskJournal::open(&path).unwrap();
    j.begin_recovery(&first).unwrap();
    let r = selection_request(&first);
    assert!(select_existing_recovery_generation(&path, &r).is_err());
    drop(j);
    let db = Connection::open(&path).unwrap();
    let mode: String = db
        .query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    drop(db);
    let before = std::fs::read(&path).unwrap();
    select_existing_recovery_generation(&path, &r).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "delete"
    );
}
