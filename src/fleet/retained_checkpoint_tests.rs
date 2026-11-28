use super::*;
#[path = "checkpoint_extra_tests.rs"]
mod extra;
#[path = "recovery_proposal_tests.rs"]
mod next_proposal_tests;
use crate::fleet::fence::OwnerFence;
use std::sync::Arc;

struct RecoveryDraftFixture {
    _temp: tempfile::TempDir,
    path: PathBuf,
    root: PathBuf,
    key: JobKey,
    owner: Uuid,
    revision: u64,
    checkpoint: crate::fleet::journal::PrefixCheckpoint,
    stage: PathBuf,
}
fn recovery_draft_fixture(data: &[u8], prefix: usize) -> RecoveryDraftFixture {
    let (temp, path, runtime) = fixture();
    let host = runtime
        .open_fleet_host(&path, InventoryLimits::default())
        .unwrap();
    let (mut source, mut recv) = open(&host, &path, data);
    recv.enable_retained_checkpoints().unwrap();
    if prefix > 0 {
        recv.write_record(&source.seal_data(0, &data[..prefix]).unwrap())
            .unwrap();
    }
    let checkpoint = recv.capture_retained_checkpoint().unwrap();
    if prefix < data.len() {
        recv.write_record(&source.seal_data(prefix as u64, &data[prefix..]).unwrap())
            .unwrap();
    }
    let owner = recv.snapshot().owner();
    let key = JobKey::from_job(recv.snapshot().job());
    let stage = recv.snapshot().stage().unwrap().path().to_owned();
    drop(recv);
    host.close().unwrap();
    let sql = rusqlite::Connection::open(&path).unwrap();
    let revision = sql
        .query_row("SELECT revision FROM ferroc_fleet_jobs_v1", [], |row| {
            row.get(0)
        })
        .unwrap();
    RecoveryDraftFixture {
        _temp: temp,
        root: path.parent().unwrap().to_owned(),
        path,
        key,
        owner,
        revision,
        checkpoint,
        stage,
    }
}
fn recovery_draft_body(path: &Path) -> String {
    rusqlite::Connection::open(path)
        .unwrap()
        .query_row("SELECT body FROM ferroc_fleet_jobs_v1", [], |row| {
            row.get(0)
        })
        .unwrap()
}
#[test]
fn draft_unrecovered_prefix_is_readonly_with_tail_and_sql_writer() {
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let before = recovery_draft_body(&f.path);
    let bytes = std::fs::read(&f.stage).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    assert!(
        db.inspect_retained_checkpoint(&f.key, &policy, Arc::default(), 8)
            .is_err()
    );
    db.connection
        .busy_timeout(Duration::from_millis(1357))
        .unwrap();
    let writer = rusqlite::Connection::open(&f.path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let draft = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
        .unwrap();
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(draft.checkpoint(), &f.checkpoint);
    assert_eq!(draft.observed_owner(), f.owner);
    assert_eq!(draft.observed_revision(), f.revision);
    assert_eq!(draft.retained_length(), 8);
    assert_eq!(draft.old_job().bytes_total, 8);
    assert_eq!(
        db.connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1357
    );
    assert_eq!(recovery_draft_body(&f.path), before);
    assert_eq!(std::fs::read(&f.stage).unwrap(), bytes);
    assert_eq!(schema(&f.path), 12);
    assert!(
        db.inspect_retained_checkpoint(&f.key, &policy, Arc::default(), 8)
            .is_err()
    );
}
#[test]
fn draft_wrong_selectors_and_budget_leave_entire_row_and_stage() {
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let before = recovery_draft_body(&f.path);
    let bytes = std::fs::read(&f.stage).unwrap();
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    for (owner, revision, budget) in [
        (Uuid::nil(), f.revision, 8),
        (Uuid::new_v4(), f.revision, 8),
        (f.owner, f.revision + 1, 8),
        (f.owner, 0, 8),
        (f.owner, f.revision, 2),
        (f.owner, f.revision, (1u64 << 30) + 1),
    ] {
        assert!(
            db.observe_recovery_draft(&f.key, &policy, Arc::default(), budget, owner, revision)
                .is_err()
        );
        assert_eq!(recovery_draft_body(&f.path), before);
        assert_eq!(std::fs::read(&f.stage).unwrap(), bytes);
    }
}
#[test]
fn draft_prefix_rewrite_and_named_substitute_refuse_without_row_write() {
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let before = recovery_draft_body(&f.path);
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&f.stage)
            .unwrap();
        file.write_all(b"xyz").unwrap();
    }
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    assert!(
        db.observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
            .is_err()
    );
    assert_eq!(recovery_draft_body(&f.path), before);
    std::fs::rename(&f.stage, f.stage.with_extension("held-original")).unwrap();
    let mut substitute = crate::fleet::identity::new_stage_private(&f.stage).unwrap();
    substitute.write_all(b"abcdefgh").unwrap();
    drop(substitute);
    assert!(
        db.observe_recovery_draft(&f.key, &policy, Arc::default(), 8, f.owner, f.revision)
            .is_err()
    );
    assert_eq!(recovery_draft_body(&f.path), before);
    assert_eq!(std::fs::read(&f.stage).unwrap(), b"abcdefgh");
}
#[test]
fn draft_zero_prefix_retains_zero_byte_slot_and_current_owner_is_not_old_owner() {
    let f = recovery_draft_fixture(b"", 0);
    let policy = Policy::new(vec![f.root.clone()], false).unwrap();
    let before = recovery_draft_body(&f.path);
    let mut db = OwnerFence::acquire(&f.path)
        .unwrap()
        .open_connection()
        .unwrap();
    let draft = db
        .observe_recovery_draft(&f.key, &policy, Arc::default(), 0, f.owner, f.revision)
        .unwrap();
    assert_eq!(draft.checkpoint().bytes(), 0);
    assert_eq!(draft.retained_length(), 0);
    assert_eq!(recovery_draft_body(&f.path), before);
    db.journal()
        .unwrap()
        .recover_stopped_owner(f.owner)
        .unwrap();
    let now = db.journal().unwrap().get(&f.key).unwrap().unwrap();
    let recovered = serde_json::to_string(&now).unwrap();
    assert!(
        db.observe_recovery_draft(
            &f.key,
            &policy,
            Arc::default(),
            0,
            now.owner(),
            now.revision()
        )
        .is_err()
    );
    assert_eq!(
        serde_json::to_string(&db.journal().unwrap().get(&f.key).unwrap().unwrap()).unwrap(),
        recovered
    );
    assert_eq!(now.stage().unwrap().reserved_bytes(), 0);
    assert!(now.stage().is_some() && now.receipt().is_none());
}
#[test]
fn draft_inventory_cli_reads_without_takeover_even_when_transfers_disabled() {
    use clap::Parser;
    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        inventory: crate::fleet::inventory_cli::InventoryArgs,
    }
    let f = recovery_draft_fixture(b"abcdefgh", 3);
    let before = recovery_draft_body(&f.path);
    let bytes = std::fs::read(&f.stage).unwrap();
    let row: serde_json::Value = serde_json::from_str(&before).unwrap();
    let digest = serde_json::from_value::<crate::fleet::journal::Snapshot>(row)
        .unwrap()
        .job()
        .digest()
        .unwrap();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let mut policy = Policy::new(vec![f.root.clone()], false).unwrap();
    policy.allow_transfers = false;
    let runtime = crate::runtime::Runtime::new(policy);
    let invoke = |revision: u64, declared_root: &Path| {
        let parsed = Cli::try_parse_from([
            "inventory",
            "--db",
            f.path.to_str().unwrap(),
            "--root",
            declared_root.to_str().unwrap(),
            "--recovery-draft",
            &hex,
            "--expected-owner",
            &f.owner.to_string(),
            "--expected-revision",
            &revision.to_string(),
            "--max-prefix-bytes",
            "8",
        ])
        .unwrap();
        crate::fleet::inventory_cli::run(&runtime, parsed.inventory)
    };
    assert!(invoke(f.revision + 1, &f.root).is_err());
    let other = f.root.join("unrelated-root");
    crate::fleet::identity::make_directory(&other).unwrap();
    let error = invoke(f.revision, &other).unwrap_err();
    assert!(format!("{error:#}").contains("outside allowed directories"));
    assert_eq!(recovery_draft_body(&f.path), before);
    let value = invoke(f.revision, &f.root).unwrap();
    let historical: crate::fleet::journal::Snapshot = serde_json::from_str(&before).unwrap();
    for refusal in [
        crate::fleet::allocation::parent(&runtime.policy, &historical).unwrap_err(),
        crate::fleet::allocation::published_parent(&runtime.policy, &historical).unwrap_err(),
    ] {
        assert!(format!("{refusal:#}").contains("transfers disabled by local policy"));
    }
    assert_eq!(value["authority"], false);
    assert_eq!(value["recordedBytes"], 8);
    assert_eq!(value["recordedSlots"], 1);
    assert_eq!(value["recoveryDraft"]["authority"], false);
    assert_eq!(value["recoveryDraft"]["snapshot"], false);
    assert_eq!(value["recoveryDraft"]["processStoppedAuthority"], false);
    assert_eq!(value["recoveryDraft"]["newGrantIssued"], false);
    assert_eq!(value["recoveryDraft"]["sourceLineageChecked"], false);
    assert_eq!(
        value["recoveryDraft"]["observation"]["observedOwner"],
        f.owner.to_string()
    );
    assert_eq!(
        value["recoveryDraft"]["observation"]["observedRevision"],
        f.revision
    );
    assert_eq!(recovery_draft_body(&f.path), before);
    assert_eq!(std::fs::read(&f.stage).unwrap(), bytes);
    assert!(!f.root.join("target.bin").exists());
}

#[test]
fn draft_without_retained_opt_in_or_with_seal_or_anonymous_stage_refuses() {
    let (_t, p, runtime) = fixture();
    let host = runtime
        .open_fleet_host(&p, InventoryLimits::default())
        .unwrap();
    let (_, recv) = open(&host, &p, b"abc");
    let key = JobKey::from_job(recv.snapshot().job());
    drop(recv);
    host.close().unwrap();
    let before = recovery_draft_body(&p);
    let row: crate::fleet::journal::Snapshot = serde_json::from_str(&before).unwrap();
    let mut db = OwnerFence::acquire(&p).unwrap().open_connection().unwrap();
    assert!(
        db.observe_recovery_draft(
            &key,
            &runtime.policy,
            Arc::default(),
            3,
            row.owner(),
            row.revision()
        )
        .is_err()
    );
    assert_eq!(recovery_draft_body(&p), before);
    drop(db);

    let (_t, p, runtime) = fixture();
    let host = runtime
        .open_fleet_host(&p, InventoryLimits::default())
        .unwrap();
    let (mut source, mut recv) = open(&host, &p, b"abc");
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"abc").unwrap())
        .unwrap();
    recv.capture_retained_checkpoint().unwrap();
    let key = JobKey::from_job(recv.snapshot().job());
    let finish = source
        .seal_control(crate::fleet::control::ControlBody::Finish(
            crate::fleet::control::Finish {
                size: 3,
                sha256: Sha256::digest(b"abc").into(),
            },
        ))
        .unwrap();
    let sealed = recv.seal_finish(&finish).unwrap();
    drop(sealed);
    host.close().unwrap();
    let before = recovery_draft_body(&p);
    let row: crate::fleet::journal::Snapshot = serde_json::from_str(&before).unwrap();
    let mut db = OwnerFence::acquire(&p).unwrap().open_connection().unwrap();
    assert!(
        db.observe_recovery_draft(
            &key,
            &runtime.policy,
            Arc::default(),
            3,
            row.owner(),
            row.revision()
        )
        .is_err()
    );
    assert_eq!(recovery_draft_body(&p), before);
    drop(db);

    #[cfg(target_os = "linux")]
    {
        let (_t, p, runtime) = fixture();
        let host = runtime
            .open_fleet_host(&p, InventoryLimits::default())
            .unwrap();
        host.resume().unwrap();
        let (_, target) = Offer::new(&p, b"abc", 0).pair();
        let recv = host.admit_linux_anonymous_receiver(target).unwrap();
        let key = JobKey::from_job(recv.snapshot().job());
        drop(recv);
        host.close().unwrap();
        let before = recovery_draft_body(&p);
        let row: crate::fleet::journal::Snapshot = serde_json::from_str(&before).unwrap();
        let mut db = OwnerFence::acquire(&p).unwrap().open_connection().unwrap();
        assert!(
            db.observe_recovery_draft(
                &key,
                &runtime.policy,
                Arc::default(),
                3,
                row.owner(),
                row.revision()
            )
            .is_err()
        );
        assert_eq!(recovery_draft_body(&p), before);
        assert_eq!(row.stage().unwrap().reserved_bytes(), 3);
        assert!(row.receipt().is_none());
    }
}

#[test]
fn explicit_pre_data_mode_persists_partial_prefix_and_survives_owner_stop_read_only() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abcdefgh");
    let owner = recv.snapshot().owner();
    let key = JobKey::from_job(recv.snapshot().job());
    recv.enable_retained_checkpoints().unwrap();
    assert_eq!(schema(&p), 12);
    recv.write_record(&source.seal_data(0, b"abc").unwrap())
        .unwrap();
    let cp = recv.capture_retained_checkpoint().unwrap();
    assert_eq!(cp.bytes(), 3);
    assert_eq!(cp.sha256(), <[u8; 32]>::from(Sha256::digest(b"abc")));
    recv.write_record(&source.seal_data(3, b"de").unwrap())
        .unwrap();
    assert_eq!(h.inventory().unwrap().recorded_usage(), (8, 1));
    drop(recv);
    h.close().unwrap();
    let fence = OwnerFence::acquire(&p).unwrap();
    let mut db = fence.open_connection().unwrap();
    assert!(
        db.inspect_retained_checkpoint(&key, &r.policy, Arc::default(), 8)
            .is_err()
    );
    db.journal().unwrap().recover_stopped_owner(owner).unwrap();
    let before = db.journal().unwrap().get(&key).unwrap().unwrap();
    db.connection
        .busy_timeout(Duration::from_millis(1357))
        .unwrap();
    let writer = rusqlite::Connection::open(&p).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let observed = db
        .inspect_retained_checkpoint(&key, &r.policy, Arc::default(), 8)
        .unwrap();
    assert_eq!(observed.checkpoint(), &cp);
    assert_eq!(observed.retained_length(), 5);
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        db.connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1357
    );
    let after = db.journal().unwrap().get(&key).unwrap().unwrap();
    assert_eq!(before.revision(), after.revision());
    assert_eq!(schema(&p), 12);
    assert!(after.stage().is_some() && after.receipt().is_none());
}
#[test]
fn default_writer_stays_schema4_and_late_opt_in_is_refused() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    recv.write_record(&source.seal_data(0, b"a").unwrap())
        .unwrap();
    assert_eq!(schema(&p), 4);
    assert!(recv.enable_retained_checkpoints().is_err());
    assert_eq!(schema(&p), 4);
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
}
#[test]
fn sql_failure_after_sync_keeps_prior_checkpoint_and_full_debt() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"a").unwrap())
        .unwrap();
    let cp = recv.capture_retained_checkpoint().unwrap();
    recv.write_record(&source.seal_data(1, b"b").unwrap())
        .unwrap();
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch("CREATE TRIGGER reject_cp BEFORE UPDATE OF body ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(ABORT,'checkpoint test fault');END;").unwrap();
    assert!(recv.capture_retained_checkpoint().is_err());
    assert!(recv.faulted);
    let key = JobKey::from_job(recv.snapshot().job());
    assert_eq!(
        h.get(&key)
            .unwrap()
            .unwrap()
            .retained_stage()
            .unwrap()
            .checkpoint()
            .unwrap(),
        &cp
    );
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
}
#[test]
fn writer_contention_fast_fails_and_restores_timeout_without_checkpoint() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"a").unwrap())
        .unwrap();
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(recv.capture_retained_checkpoint().is_err());
    c.execute_batch("ROLLBACK").unwrap();
    assert!(
        recv.snapshot()
            .retained_stage()
            .unwrap()
            .checkpoint()
            .is_none()
    );
    let guard = h.database.lock().unwrap();
    let timeout: i64 = guard
        .as_ref()
        .unwrap()
        .connection
        .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
        .unwrap();
    assert_eq!(timeout, 5000);
}
#[test]
fn previous_prefix_rewrite_cannot_be_hidden_by_advancing_checkpoint() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abcdefgh");
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"abc").unwrap())
        .unwrap();
    let cp = recv.capture_retained_checkpoint().unwrap();
    recv.write_record(&source.seal_data(3, b"de").unwrap())
        .unwrap();
    recv.file.seek(SeekFrom::Start(0)).unwrap();
    recv.file.write_all(b"z").unwrap();
    assert!(recv.capture_retained_checkpoint().is_err());
    let key = JobKey::from_job(recv.snapshot().job());
    assert_eq!(
        h.get(&key)
            .unwrap()
            .unwrap()
            .retained_stage()
            .unwrap()
            .checkpoint()
            .unwrap(),
        &cp
    );
}
#[test]
fn stopped_owner_same_size_prefix_mutation_is_rejected_without_releasing_debt() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    let owner = recv.snapshot().owner();
    let key = JobKey::from_job(recv.snapshot().job());
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"ab").unwrap())
        .unwrap();
    recv.capture_retained_checkpoint().unwrap();
    let stage = recv.snapshot().stage().unwrap().path().to_owned();
    drop(recv);
    h.close().unwrap();
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .open(&stage)
        .unwrap();
    f.write_all(b"zz").unwrap();
    drop(f);
    let fence = OwnerFence::acquire(&p).unwrap();
    let mut db = fence.open_connection().unwrap();
    db.journal().unwrap().recover_stopped_owner(owner).unwrap();
    assert!(
        db.inspect_retained_checkpoint(&key, &r.policy, Arc::default(), 3)
            .is_err()
    );
    let s = db.journal().unwrap().get(&key).unwrap().unwrap();
    assert_eq!(s.stage().unwrap().reserved_bytes(), 3);
}
#[test]
fn schema_downgrade_cannot_load_retained_metadata() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (_, mut recv) = open(&h, &p, b"abc");
    recv.enable_retained_checkpoints().unwrap();
    let key = JobKey::from_job(recv.snapshot().job());
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute("UPDATE ferroc_fleet_meta SET version=11", [])
        .unwrap();
    assert!(h.get(&key).is_err());
    assert!(h.inventory().is_err());
}

#[test]
fn post_sql_expiry_reports_failure_but_retains_committed_checkpoint_and_debt() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"a").unwrap())
        .unwrap();
    let key = JobKey::from_job(recv.snapshot().job());
    assert!(
        recv.checkpoint_after_commit(|this| {
            this.records.test_expire();
            Ok(())
        })
        .is_err()
    );
    assert!(recv.faulted);
    let s = h.get(&key).unwrap().unwrap();
    assert_eq!(s.retained_stage().unwrap().checkpoint().unwrap().bytes(), 1);
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
}
#[test]
fn cancellation_or_expiry_before_capture_never_creates_checkpoint() {
    for expire in [false, true] {
        let (_t, p, r) = fixture();
        let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
        let (mut source, mut recv) = open(&h, &p, b"abc");
        recv.enable_retained_checkpoints().unwrap();
        recv.write_record(&source.seal_data(0, b"a").unwrap())
            .unwrap();
        let key = JobKey::from_job(recv.snapshot().job());
        if expire {
            recv.records.test_expire();
        } else {
            h.cancel(&key, recv.snapshot().revision()).unwrap();
        }
        assert!(recv.capture_retained_checkpoint().is_err());
        assert!(
            h.get(&key)
                .unwrap()
                .unwrap()
                .retained_stage()
                .unwrap()
                .checkpoint()
                .is_none()
        );
        assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
    }
}
#[test]
fn out_of_order_tail_is_zero_checkpoint_not_coverage_and_later_prefix_advances() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(2, b"c").unwrap())
        .unwrap();
    let cp = recv.capture_retained_checkpoint().unwrap();
    assert_eq!(cp.bytes(), 0);
    recv.write_record(&source.seal_data(0, b"ab").unwrap())
        .unwrap();
    let next = recv.capture_retained_checkpoint().unwrap();
    assert_eq!(next.bytes(), 3);
    assert!(next.revision() > cp.revision());
    assert_eq!(schema(&p), 12);
}
#[test]
fn schema_twelve_survives_seal_intent_and_windows_settlement() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"abc").unwrap())
        .unwrap();
    let cp = recv.capture_retained_checkpoint().unwrap();
    let finish = source
        .seal_control(crate::fleet::control::ControlBody::Finish(
            crate::fleet::control::Finish {
                size: 3,
                sha256: Sha256::digest(b"abc").into(),
            },
        ))
        .unwrap();
    let sealed = recv.seal_finish(&finish).unwrap();
    assert_eq!(schema(&p), 12);
    let candidate = sealed.prepare_commit().unwrap();
    assert_eq!(schema(&p), 12);
    assert_eq!(
        candidate.snapshot().retained_stage().unwrap().checkpoint(),
        Some(&cp)
    );
    #[cfg(windows)]
    {
        let renamed = candidate.attempt_local_publication().unwrap();
        assert_eq!(schema(&p), 12);
        let observed = renamed.record_target_observation().unwrap();
        assert_eq!(schema(&p), 12);
        let finished = observed.settle_local().unwrap();
        assert_eq!(schema(&p), 12);
        assert_eq!(finished.snapshot().phase(), Phase::Completed);
        assert_eq!(
            finished.snapshot().retained_stage().unwrap().checkpoint(),
            Some(&cp)
        );
        assert_eq!(h.inventory().unwrap().recorded_usage(), (0, 0));
    }
}
#[test]
fn stopped_checkpoint_budget_and_stage_replacement_fail_read_only() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    let owner = recv.snapshot().owner();
    let key = JobKey::from_job(recv.snapshot().job());
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"ab").unwrap())
        .unwrap();
    recv.capture_retained_checkpoint().unwrap();
    let stage = recv.snapshot().stage().unwrap().path().to_owned();
    drop(recv);
    h.close().unwrap();
    let fence = OwnerFence::acquire(&p).unwrap();
    let mut db = fence.open_connection().unwrap();
    db.journal().unwrap().recover_stopped_owner(owner).unwrap();
    assert!(
        db.inspect_retained_checkpoint(&key, &r.policy, Arc::default(), 1)
            .is_err()
    );
    assert!(
        db.inspect_retained_checkpoint(&key, &r.policy, Arc::default(), 1024 * 1024 * 1024 + 1)
            .is_err()
    );
    std::fs::rename(&stage, stage.with_extension("held-original")).unwrap();
    let mut f = crate::fleet::identity::new_stage_private(&stage).unwrap();
    f.write_all(b"ab").unwrap();
    drop(f);
    assert!(
        db.inspect_retained_checkpoint(&key, &r.policy, Arc::default(), 3)
            .is_err()
    );
    let s = db.journal().unwrap().get(&key).unwrap().unwrap();
    assert_eq!(s.stage().unwrap().reserved_bytes(), 3);
    assert!(s.receipt().is_none());
}
#[cfg(target_os = "linux")]
#[test]
fn anonymous_receiver_never_enables_retained_schema_or_checkpoint() {
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    h.resume().unwrap();
    let (_, target) = Offer::new(&p, b"abc", 0).pair();
    let mut recv = h.admit_linux_anonymous_receiver(target).unwrap();
    assert!(recv.enable_retained_checkpoints().is_err());
    assert_eq!(schema(&p), 11);
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
}
#[cfg(windows)]
#[test]
#[ignore = "explicit actual archived schema11 CLI; FERROC_CHECKPOINT_OLD_READER"]
fn actual_schema11_cli_refuses_twelve_without_changing_stage_or_row() {
    use std::process::Command;
    let exe = PathBuf::from(
        std::env::var_os("FERROC_CHECKPOINT_OLD_READER").expect("explicit old reader required"),
    );
    let old = std::fs::read(&exe).unwrap();
    let image_hash = Sha256::digest(&old);
    let (_t, p, r) = fixture();
    let h = r.open_fleet_host(&p, InventoryLimits::default()).unwrap();
    let (mut source, mut recv) = open(&h, &p, b"abc");
    let key = JobKey::from_job(recv.snapshot().job());
    recv.enable_retained_checkpoints().unwrap();
    recv.write_record(&source.seal_data(0, b"ab").unwrap())
        .unwrap();
    recv.capture_retained_checkpoint().unwrap();
    let before = serde_json::to_value(recv.snapshot()).unwrap();
    let stage = recv.snapshot().stage().unwrap().path().to_owned();
    drop(recv);
    h.close().unwrap();
    let output = Command::new(&exe)
        .arg("--allow-dir")
        .arg(p.parent().unwrap())
        .args(["fleet-inventory", "--db"])
        .arg(&p)
        .arg("--root")
        .arg(p.parent().unwrap())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("schema"), "{stderr}");
    assert_eq!(schema(&p), 12);
    assert_eq!(std::fs::read(&stage).unwrap(), b"ab");
    let f = OwnerFence::acquire(&p).unwrap();
    let mut db = f.open_connection().unwrap();
    assert_eq!(
        serde_json::to_value(db.journal().unwrap().get(&key).unwrap().unwrap()).unwrap(),
        before
    );
    assert_eq!(Sha256::digest(std::fs::read(exe).unwrap()), image_hash);
    println!(
        "OLD_READER_SCHEMA12_REJECTED image_sha256={image_hash:x} row_stage_and_debt_unchanged"
    );
}
