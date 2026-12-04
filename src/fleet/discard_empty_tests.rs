use super::*;
use crate::fleet::{
    fence::OwnerFence,
    identity::{make_directory, new_private, open_private},
    inventory::InventoryLimits,
    job::{JobSpec, RoutePolicy},
    protocol::{Binding, device_digest},
};
use clap::Parser;
use rusqlite::Connection;
use std::{
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use uuid::Uuid;
struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    path: PathBuf,
    policy: Policy,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("private");
        make_directory(&root).unwrap();
        let path = root.join("host.db");
        drop(new_private(&path).unwrap());
        let policy = Policy::new(vec![root.clone()], false).unwrap();
        Self {
            _temp: temp,
            root,
            path,
            policy,
        }
    }
    fn reserve(&self, bound: bool, bytes: u64) -> (OwnerFence, FencedConnection, Snapshot) {
        let fence = OwnerFence::acquire(&self.path).unwrap();
        let mut db = fence.open_connection().unwrap();
        let job = JobSpec {
            version: crate::fleet::job::JOB_VERSION,
            fleet_id: Uuid::new_v4(),
            source_device: device_digest("source").unwrap(),
            target_device: device_digest("target").unwrap(),
            transfer_id: Uuid::new_v4(),
            file_id: Uuid::new_v4(),
            source_path: self.root.join("source.bin").to_str().unwrap().into(),
            destination_path: self.root.join("target.bin").to_str().unwrap().into(),
            bytes_total: bytes,
            sha256: [3; 32],
            overwrite: false,
            pre_image_sha256: None,
            route: RoutePolicy::RelayOnly,
            deadline_ms: 60100,
            idempotency_key: "discard-empty".into(),
        };
        let key = JobKey::from_job(&job);
        let (_, s) = db.journal().unwrap().admit(job, 200).unwrap();
        let mut s = db
            .reserve_stage(
                &key,
                s.revision(),
                &self.policy,
                Arc::default(),
                InventoryLimits::default(),
            )
            .unwrap();
        if bound {
            s = db
                .create_reserved_stage(&key, s.revision(), &self.policy, Arc::default())
                .unwrap();
        }
        (fence, db, s)
    }
    fn stopped(&self, bound: bool, bytes: u64) -> (FencedConnection, Snapshot) {
        let (f, db, _) = self.reserve(bound, bytes);
        let old = f.owner();
        drop(db);
        drop(f);
        let fence = OwnerFence::acquire(&self.path).unwrap();
        let mut db = fence.open_connection().unwrap();
        let s = db
            .journal()
            .unwrap()
            .recover_stopped_owner(old)
            .unwrap()
            .pop()
            .unwrap();
        (db, s)
    }
}
fn key(s: &Snapshot) -> JobKey {
    JobKey::from_job(s.job())
}
fn approve(db: &mut FencedConnection, s: &Snapshot, p: &Policy) -> EmptyStageApproval {
    EmptyStageApproval::approve_observed(
        db.inspect_empty_discard(&key(s), p, Arc::default())
            .unwrap()
            .fingerprint(),
    )
}
fn stored(db: &mut FencedConnection, s: &Snapshot) -> String {
    serde_json::to_string(&db.journal().unwrap().get(&key(s)).unwrap().unwrap()).unwrap()
}
fn discard(
    db: &mut FencedConnection,
    s: &Snapshot,
    p: &Policy,
    a: EmptyStageApproval,
) -> Result<Snapshot> {
    db.discard_empty_stage(&key(s), s.revision(), p, Arc::default(), a)
}
#[test]
fn original_handle_discards_only_empty_v3_and_releases_byte_and_zero_byte_slots() {
    for bytes in [0, 4096] {
        let f = Fixture::new();
        let (mut db, s) = f.stopped(true, bytes);
        let path = s.stage().unwrap().path().to_owned();
        let id = s
            .stage()
            .unwrap()
            .allocation()
            .unwrap()
            .file_id()
            .unwrap()
            .to_owned();
        let a = approve(&mut db, &s, &f.policy);
        let done = discard(&mut db, &s, &f.policy, a).unwrap();
        assert!(!path.exists());
        assert!(done.stage().is_none());
        assert_eq!(done.phase(), crate::fleet::state::Phase::Cancelled);
        assert_eq!(
            done.absence_release()
                .unwrap()
                .original_allocation()
                .allocation()
                .unwrap()
                .file_id(),
            Some(id.as_str())
        );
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
        assert!(
            discard(
                &mut db,
                &s,
                &f.policy,
                EmptyStageApproval::approve_observed([0; 32])
            )
            .is_err()
        );
        assert!(!Path::new(&s.job().destination_path).exists());
    }
}
#[test]
fn live_origin_and_unrecovered_owner_cannot_discard() {
    let f = Fixture::new();
    let (old, mut db, s) = f.reserve(true, 4096);
    let before = stored(&mut db, &s);
    let a = approve(&mut db, &s, &f.policy);
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert_eq!(stored(&mut db, &s), before);
    let path = s.stage().unwrap().path().to_owned();
    drop(db);
    drop(old);
    let fence = OwnerFence::acquire(&f.path).unwrap();
    let mut db = fence.open_connection().unwrap();
    let a = approve(&mut db, &s, &f.policy);
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert!(path.exists());
    assert_eq!(stored(&mut db, &s), before);
}
#[test]
fn unbound_and_nonempty_objects_are_never_discarded() {
    for bound in [false, true] {
        let f = Fixture::new();
        let (mut db, s) = f.stopped(bound, 4096);
        let path = s.stage().unwrap().path();
        if bound {
            std::fs::write(path, b"must-keep").unwrap();
        } else {
            let mut out = new_private(path).unwrap();
            out.write_all(b"unbound").unwrap();
        }
        let before = stored(&mut db, &s);
        let contents = std::fs::read(path).unwrap();
        let a = approve(&mut db, &s, &f.policy);
        assert!(discard(&mut db, &s, &f.policy, a).is_err());
        assert_eq!(std::fs::read(path).unwrap(), contents);
        assert_eq!(stored(&mut db, &s), before);
    }
}
#[test]
fn changed_fingerprint_revision_and_scope_keep_full_row_and_file() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let before = stored(&mut db, &s);
    assert!(
        discard(
            &mut db,
            &s,
            &f.policy,
            EmptyStageApproval::approve_observed([0; 32])
        )
        .is_err()
    );
    let a = approve(&mut db, &s, &f.policy);
    assert!(
        db.discard_empty_stage(&key(&s), s.revision() + 1, &f.policy, Arc::default(), a)
            .is_err()
    );
    let other = f.root.join("allowed");
    make_directory(&other).unwrap();
    let p = Policy::new(vec![other], false).unwrap();
    let a = approve(&mut db, &s, &f.policy);
    assert!(discard(&mut db, &s, &p, a).is_err());
    assert_eq!(stored(&mut db, &s), before);
    assert!(s.stage().unwrap().path().exists());
}
#[test]
fn delete_denial_and_open_writer_refuse_without_mutation() {
    for writer in [false, true] {
        let f = Fixture::new();
        let (mut db, s) = f.stopped(true, 4096);
        let before = stored(&mut db, &s);
        let path = s.stage().unwrap().path();
        let held = if writer {
            std::fs::OpenOptions::new()
                .write(true)
                .share_mode(7)
                .open(path)
                .unwrap()
        } else {
            open_private(path, false).unwrap()
        };
        let a = approve(&mut db, &s, &f.policy);
        assert!(discard(&mut db, &s, &f.policy, a).is_err());
        assert_eq!(stored(&mut db, &s), before);
        assert!(path.exists());
        drop(held);
    }
}
#[test]
fn readonly_attribute_failure_keeps_file_and_allocation() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let path = s.stage().unwrap().path();
    let original = std::fs::metadata(path).unwrap().permissions();
    let mut ro = original.clone();
    ro.set_readonly(true);
    std::fs::set_permissions(path, ro).unwrap();
    let before = stored(&mut db, &s);
    let a = approve(&mut db, &s, &f.policy);
    let outcome = discard(&mut db, &s, &f.policy, a);
    std::fs::set_permissions(path, original).unwrap();
    assert!(outcome.is_err());
    assert_eq!(stored(&mut db, &s), before);
    assert!(path.exists());
}
#[test]
fn substitution_before_reopen_never_deletes_either_object() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let a = approve(&mut db, &s, &f.policy);
    let path = s.stage().unwrap().path();
    let moved = f.root.join("held-original");
    let before = stored(&mut db, &s);
    let result = remove_between(
        &s,
        &db.fence,
        &f.policy,
        &a,
        || {
            std::fs::rename(path, &moved)?;
            let mut replacement = new_private(path)?;
            replacement.write_all(b"substitute")?;
            Ok(())
        },
        || Ok(()),
    );
    assert!(result.is_err());
    assert!(moved.exists());
    assert_eq!(std::fs::read(path).unwrap(), b"substitute");
    assert_eq!(stored(&mut db, &s), before);
}
#[test]
fn content_change_before_exclusive_reopen_is_preserved() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let a = approve(&mut db, &s, &f.policy);
    let path = s.stage().unwrap().path();
    let result = remove_between(
        &s,
        &db.fence,
        &f.policy,
        &a,
        || {
            std::fs::write(path, b"late")?;
            Ok(())
        },
        || Ok(()),
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"late");
}
#[test]
fn replacement_after_close_is_not_removed_or_released() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let a = approve(&mut db, &s, &f.policy);
    let path = s.stage().unwrap().path();
    let before = stored(&mut db, &s);
    let result = remove_between(
        &s,
        &db.fence,
        &f.policy,
        &a,
        || Ok(()),
        || {
            let mut replacement = new_private(path)?;
            replacement.write_all(b"new")?;
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"new");
    assert_eq!(stored(&mut db, &s), before);
}
#[test]
fn sql_writer_refuses_before_disposition_and_restores_timeout() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let a = approve(&mut db, &s, &f.policy);
    let before = stored(&mut db, &s);
    db.connection
        .busy_timeout(Duration::from_millis(137))
        .unwrap();
    let writer = Connection::open(&f.path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let start = std::time::Instant::now();
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(
        db.connection
            .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        137
    );
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(stored(&mut db, &s), before);
    assert!(s.stage().unwrap().path().exists());
}
#[test]
fn sql_failure_after_disposition_keeps_debt_for_explicit_absence_recheck() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let a = approve(&mut db, &s, &f.policy);
    let before = stored(&mut db, &s);
    db.connection.execute_batch("CREATE TRIGGER reject_release BEFORE UPDATE ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(ABORT,'fixture sql failure'); END;").unwrap();
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert!(!s.stage().unwrap().path().exists());
    assert_eq!(stored(&mut db, &s), before);
    db.connection
        .execute_batch("DROP TRIGGER reject_release")
        .unwrap();
    let fresh = db
        .inspect_allocation(&key(&s), &f.policy, Arc::default())
        .unwrap();
    assert!(fresh.eligible_for_absence_release());
    let done = db
        .release_absent_allocation(
            &key(&s),
            s.revision(),
            &f.policy,
            AbsenceApproval::approve_expected_fingerprint(fresh.fingerprint()),
            Arc::default(),
        )
        .unwrap();
    assert!(done.stage().is_none());
}
#[test]
fn receiving_commit_and_receipt_states_refuse_even_for_empty_files() {
    for phase in 4..=9 {
        let f = Fixture::new();
        let (fence, mut db, mut s) = f.reserve(true, 0);
        let k = key(&s);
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
        s = db
            .journal()
            .unwrap()
            .begin_receive(&k, s.revision())
            .unwrap();
        if phase >= 5 {
            s = db
                .journal()
                .unwrap()
                .seal_data(&k, s.revision(), b.clone())
                .unwrap();
        }
        if phase >= 6 {
            s = db
                .journal()
                .unwrap()
                .reserve_sealed_commit(&k, s.revision(), b.clone())
                .unwrap();
        }
        if phase >= 7 {
            s = db
                .journal()
                .unwrap()
                .mark_publication_attempt(&k, s.revision())
                .unwrap();
        }
        if phase >= 8 {
            let a = s.stage().unwrap().allocation().unwrap();
            let file = a.file_id().unwrap().to_owned();
            let parent = a.parent_id().to_owned();
            s = db
                .journal()
                .unwrap()
                .record_target_observation(
                    &k,
                    s.revision(),
                    b.clone(),
                    file.clone(),
                    parent.clone(),
                )
                .unwrap();
            if phase == 9 {
                s = db
                    .journal()
                    .unwrap()
                    .settle_live_target(&k, s.revision(), b, file, parent)
                    .unwrap();
            }
        }
        let before = stored(&mut db, &s);
        assert!(
            discard(
                &mut db,
                &s,
                &f.policy,
                EmptyStageApproval::approve_observed([0; 32])
            )
            .is_err(),
            "phase{phase}"
        );
        assert_eq!(stored(&mut db, &s), before);
        drop(fence);
    }
}
#[test]
fn hardlink_alias_blocks_disposition_without_removing_names() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let a = approve(&mut db, &s, &f.policy);
    let path = s.stage().unwrap().path();
    let alias = f.root.join("alias");
    std::fs::hard_link(path, &alias).unwrap();
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert!(path.exists() && alias.exists());
}
#[test]
fn disabled_transfer_policy_still_allows_explicit_local_empty_disposal() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let mut policy = f.policy.clone();
    policy.allow_transfers = false;
    let a = approve(&mut db, &s, &policy);
    let done = discard(&mut db, &s, &policy, a).unwrap();
    assert!(done.stage().is_none());
    assert!(!s.stage().unwrap().path().exists());
    assert_eq!(done.phase(), crate::fleet::state::Phase::Cancelled);
}
#[test]
fn held_reader_delays_removal_and_retains_debt_until_fresh_explicit_release() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let path = s.stage().unwrap().path();
    let reader = open_stage(path).unwrap();
    use crate::fleet::identity_windows::observed_file_id_and_links as native_identity;
    let original = native_identity(&reader).unwrap();
    assert_eq!(original.0, file_id(&reader).unwrap());
    assert_eq!(original.1, 1);
    let before = stored(&mut db, &s);
    let a = approve(&mut db, &s, &f.policy);
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert_eq!(stored(&mut db, &s), before);
    let pending = native_identity(&reader).unwrap();
    assert_eq!(pending.0, original.0);
    assert_eq!(pending.1, 0);
    assert!(
        file_id(&reader).is_err(),
        "production single-link gate must stay strict"
    );
    println!(
        "EMPTY_STAGE_PENDING_LINKS={}→{} original={}",
        original.1, pending.1, original.0
    );
    drop(reader);
    assert!(
        matches!(std::fs::symlink_metadata(path), Err(e) if e.kind()==std::io::ErrorKind::NotFound)
    );
    let fresh = db
        .inspect_allocation(&key(&s), &f.policy, Arc::default())
        .unwrap();
    assert!(fresh.eligible_for_absence_release());
    let done = db
        .release_absent_allocation(
            &key(&s),
            s.revision(),
            &f.policy,
            AbsenceApproval::approve_expected_fingerprint(fresh.fingerprint()),
            Arc::default(),
        )
        .unwrap();
    assert!(done.stage().is_none());
}
#[test]
fn alternate_stream_on_zero_length_stage_is_preserved_with_full_debt() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let path = s.stage().unwrap().path();
    let stream = PathBuf::from(format!("{}:preserve", path.display()));
    std::fs::write(&stream, b"important alternate data").unwrap();
    assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
    let before = stored(&mut db, &s);
    let a = approve(&mut db, &s, &f.policy);
    let result = discard(&mut db, &s, &f.policy, a);
    assert!(
        result.is_err(),
        "alternate stream was discarded: {result:?}"
    );
    assert_eq!(std::fs::read(stream).unwrap(), b"important alternate data");
    assert!(path.exists());
    assert_eq!(stored(&mut db, &s), before);
}

#[test]
fn existing_destination_is_never_touched_and_blocks_empty_stage_discard() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let target = Path::new(&s.job().destination_path);
    let mut file = new_private(target).unwrap();
    file.write_all(b"published-or-unrelated").unwrap();
    drop(file);
    let before = stored(&mut db, &s);
    let a = approve(&mut db, &s, &f.policy);
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert_eq!(stored(&mut db, &s), before);
    assert_eq!(std::fs::read(target).unwrap(), b"published-or-unrelated");
    assert!(s.stage().unwrap().path().exists());
}

fn approve_bytes(
    db: &mut FencedConnection,
    s: &Snapshot,
    p: &Policy,
    bytes: &[u8],
) -> EmptyStageApproval {
    let fingerprint = db
        .inspect_empty_discard(&key(s), p, Arc::default())
        .unwrap()
        .fingerprint();
    EmptyStageApproval::approve_content(
        fingerprint,
        bytes.len() as u64,
        Sha256::digest(bytes).into(),
    )
    .unwrap()
}
#[test]
fn exact_nonempty_content_ladder_releases_only_approved_v3_object() {
    for length in [3, 131073, 8 * 1024 * 1024] {
        let f = Fixture::new();
        let (mut db, s) = f.stopped(true, length as u64);
        let data = vec![0xa5; length];
        std::fs::write(s.stage().unwrap().path(), &data).unwrap();
        let mut policy = f.policy.clone();
        policy.allow_transfers = false;
        let a = approve_bytes(&mut db, &s, &policy, &data);
        let done = discard(&mut db, &s, &policy, a).unwrap();
        assert!(!s.stage().unwrap().path().exists());
        assert!(done.stage().is_none());
        assert_eq!(done.phase(), crate::fleet::state::Phase::Cancelled);
        assert_eq!(done.received(), 0);
        assert!(done.receipt().is_none());
        assert_eq!(
            done.absence_release().unwrap().original_allocation(),
            s.stage().unwrap()
        );
        assert_eq!(
            db.inventory(
                &policy,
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
fn nonempty_bad_sha_never_deletes_or_releases() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let data = vec![0x7b; 4096];
    let path = s.stage().unwrap().path();
    std::fs::write(path, &data).unwrap();
    let fingerprint = db
        .inspect_empty_discard(&key(&s), &f.policy, Arc::default())
        .unwrap()
        .fingerprint();
    let a = EmptyStageApproval::approve_content(
        fingerprint,
        4096,
        Sha256::digest(vec![0x7c; 4096]).into(),
    )
    .unwrap();
    let before = stored(&mut db, &s);
    let result = discard(&mut db, &s, &f.policy, a);
    assert!(result.is_err(), "wrong SHA was accepted: {result:?}");
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert_eq!(stored(&mut db, &s), before);
}
#[test]
fn nonempty_wrong_length_or_old_empty_approval_keeps_bytes_and_debt() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let path = s.stage().unwrap().path();
    std::fs::write(path, b"abc").unwrap();
    let before = stored(&mut db, &s);
    let empty = approve(&mut db, &s, &f.policy);
    assert!(discard(&mut db, &s, &f.policy, empty).is_err());
    let fingerprint = db
        .inspect_empty_discard(&key(&s), &f.policy, Arc::default())
        .unwrap()
        .fingerprint();
    let wrong =
        EmptyStageApproval::approve_content(fingerprint, 4, Sha256::digest(b"abc").into()).unwrap();
    assert!(discard(&mut db, &s, &f.policy, wrong).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"abc");
    assert_eq!(stored(&mut db, &s), before);
}
#[test]
fn nonempty_same_size_change_before_reopen_fails_full_hash() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let path = s.stage().unwrap().path();
    std::fs::write(path, b"abc").unwrap();
    let before = stored(&mut db, &s);
    let a = approve_bytes(&mut db, &s, &f.policy, b"abc");
    let outcome = remove_between(
        &s,
        &db.fence,
        &f.policy,
        &a,
        || {
            std::fs::write(path, b"xyz")?;
            Ok(())
        },
        || Ok(()),
    );
    assert!(outcome.is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"xyz");
    assert_eq!(stored(&mut db, &s), before);
}
#[test]
fn nonempty_alternate_stream_and_writer_remain_refusals() {
    for stream in [false, true] {
        let f = Fixture::new();
        let (mut db, s) = f.stopped(true, 4096);
        let path = s.stage().unwrap().path();
        std::fs::write(path, b"abc").unwrap();
        let ads = PathBuf::from(format!("{}:preserve", path.display()));
        let writer = if stream {
            std::fs::write(&ads, b"alternate").unwrap();
            None
        } else {
            Some(
                std::fs::OpenOptions::new()
                    .write(true)
                    .share_mode(7)
                    .open(path)
                    .unwrap(),
            )
        };
        let before = stored(&mut db, &s);
        let a = approve_bytes(&mut db, &s, &f.policy, b"abc");
        assert!(discard(&mut db, &s, &f.policy, a).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"abc");
        if stream {
            assert_eq!(std::fs::read(ads).unwrap(), b"alternate");
        }
        assert_eq!(stored(&mut db, &s), before);
        drop(writer);
    }
}
#[test]
fn nonempty_sql_failure_after_removal_keeps_full_reservation() {
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 4096);
    let path = s.stage().unwrap().path();
    std::fs::write(path, b"approved partial stage").unwrap();
    let before = stored(&mut db, &s);
    let a = approve_bytes(&mut db, &s, &f.policy, b"approved partial stage");
    db.connection.execute_batch("CREATE TRIGGER reject_content BEFORE UPDATE ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(ABORT,'fixture postdiscard failure'); END;").unwrap();
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert!(
        matches!(std::fs::symlink_metadata(path),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
    );
    assert_eq!(stored(&mut db, &s), before);
    db.connection
        .execute_batch("DROP TRIGGER reject_content")
        .unwrap();
    let v = db
        .inspect_allocation(&key(&s), &f.policy, Arc::default())
        .unwrap();
    assert!(v.eligible_for_absence_release());
    let done = db
        .release_absent_allocation(
            &key(&s),
            s.revision(),
            &f.policy,
            AbsenceApproval::approve_expected_fingerprint(v.fingerprint()),
            Arc::default(),
        )
        .unwrap();
    assert!(done.stage().is_none());
}
#[test]
fn exact_content_cannot_turn_received_v4_into_absence_release() {
    let f = Fixture::new();
    let (old, mut db, s) = f.reserve(true, 4096);
    let owner = old.owner();
    let k = key(&s);
    std::fs::write(s.stage().unwrap().path(), b"abc").unwrap();
    let s = db
        .journal()
        .unwrap()
        .begin_receive(&k, s.revision())
        .unwrap();
    let _ = db.journal().unwrap().progress(&k, s.revision(), 3).unwrap();
    drop(db);
    drop(old);
    let fence = OwnerFence::acquire(&f.path).unwrap();
    let mut db = fence.open_connection().unwrap();
    let s = db
        .journal()
        .unwrap()
        .recover_stopped_owner(owner)
        .unwrap()
        .pop()
        .unwrap();
    let before = stored(&mut db, &s);
    let a = approve_bytes(&mut db, &s, &f.policy, b"abc");
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert_eq!(stored(&mut db, &s), before);
    assert_eq!(std::fs::read(s.stage().unwrap().path()).unwrap(), b"abc");
    assert_eq!(s.received(), 3);
}
#[test]
fn content_read_bound_and_reserved_size_are_enforced() {
    assert!(EmptyStageApproval::approve_content([0; 32], 0, [0; 32]).is_err());
    assert!(EmptyStageApproval::approve_content([0; 32], (1u64 << 30) + 1, [0; 32]).is_err());
    let f = Fixture::new();
    let (mut db, s) = f.stopped(true, 3);
    let before = stored(&mut db, &s);
    std::fs::write(s.stage().unwrap().path(), b"over").unwrap();
    let a = approve_bytes(&mut db, &s, &f.policy, b"over");
    assert!(discard(&mut db, &s, &f.policy, a).is_err());
    assert_eq!(stored(&mut db, &s), before);
    assert_eq!(std::fs::read(s.stage().unwrap().path()).unwrap(), b"over");
}
#[test]
#[ignore = "explicit same-source content discard CLI; FERROC_TEST_BINARY required"]
fn stock_cli_content_discard_requires_exact_sha_and_rejects_replay() {
    let binary = std::env::var_os("FERROC_TEST_BINARY").expect("same-source CLI");
    for valid in [false, true] {
        let f = Fixture::new();
        let (old, db, s) = f.reserve(true, 131073);
        let owner = old.owner();
        let data = vec![0x3a; 131073];
        let path = s.stage().unwrap().path();
        std::fs::write(path, &data).unwrap();
        drop(db);
        drop(old);
        let expected = if valid {
            Sha256::digest(&data)
        } else {
            Sha256::digest(b"wrong")
        };
        let hash: String = expected.iter().map(|b| format!("{b:02x}")).collect();
        let mut args = cli_args(&f, &s, owner);
        args[0] = "fleet-release".into();
        let flag = args
            .iter()
            .position(|s| s == "--discard-empty-stage")
            .unwrap();
        args[flag] = "--discard-stage".into();
        args.extend([
            "--expected-bytes".into(),
            data.len().to_string(),
            "--expected-sha256".into(),
            hash.clone(),
        ]);
        args.splice(
            0..0,
            [
                "--no-transfers".into(),
                "--allow-dir".into(),
                f.root.display().to_string(),
            ],
        );
        let output = std::process::Command::new(&binary)
            .args(&args)
            .output()
            .unwrap();
        if valid {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let v: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(v["discardedStage"]["observedBytes"], 131073);
            assert_eq!(v["discardedStage"]["observedSha256"], hash);
            assert_eq!(v["discardedStage"]["dataReceipt"], false);
            assert!(v["discardedStage"]["physicalBytesReclaimed"].is_null());
            assert_eq!(v["recordedSlots"], 0);
            assert!(!path.exists());
            assert!(
                !std::process::Command::new(&binary)
                    .args(&args)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            println!("CONTENT_DISCARD_STOCK={v}");
        } else {
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("SHA-256 differs"));
            assert_eq!(std::fs::read(path).unwrap(), data);
            let fence = OwnerFence::acquire(&f.path).unwrap();
            let mut db = fence.open_connection().unwrap();
            let current = db.journal().unwrap().get(&key(&s)).unwrap().unwrap();
            assert_eq!(current.stage(), s.stage());
            assert_eq!(current.received(), 0);
            assert!(current.receipt().is_none());
        }
    }
}

#[derive(Parser)]
struct Cli {
    #[command(flatten)]
    args: crate::fleet::release_cli::ReleaseArgs,
}
fn cli_args(f: &Fixture, s: &Snapshot, owner: Uuid) -> Vec<String> {
    let digest: String = s
        .job()
        .digest()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    vec![
        "release".into(),
        "--db".into(),
        f.path.display().to_string(),
        "--root".into(),
        f.root.display().to_string(),
        "--recover-owner".into(),
        owner.to_string(),
        "--release".into(),
        "--digest".into(),
        digest,
        "--discard-empty-stage".into(),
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
    ]
}
#[test]
fn cli_exact_selectors_settle_and_replay_refuses() {
    let f = Fixture::new();
    let (old, db, s) = f.reserve(true, 4096);
    let owner = old.owner();
    drop(db);
    drop(old);
    let args = cli_args(&f, &s, owner);
    let rt = crate::runtime::Runtime::new(f.policy.clone());
    let out = crate::fleet::release_cli::run(&rt, Cli::try_parse_from(args.clone()).unwrap().args)
        .unwrap();
    assert_eq!(out["recordedBytes"], 0);
    assert_eq!(out["recordedSlots"], 0);
    assert_eq!(out["discardedEmptyStage"]["physicalBytesReclaimed"], 0);
    assert!(!s.stage().unwrap().path().exists());
    assert!(crate::fleet::release_cli::run(&rt, Cli::try_parse_from(args).unwrap().args).is_err());
}
#[test]
fn cli_wrong_pre_recovery_selector_keeps_entire_row() {
    let f = Fixture::new();
    let (old, mut db, s) = f.reserve(true, 4096);
    let owner = old.owner();
    let before = stored(&mut db, &s);
    drop(db);
    drop(old);
    let mut args = cli_args(&f, &s, owner);
    let i = args
        .iter()
        .position(|s| s == "--expected-revision")
        .unwrap();
    args[i + 1] = (s.revision() + 1).to_string();
    let rt = crate::runtime::Runtime::new(f.policy.clone());
    assert!(crate::fleet::release_cli::run(&rt, Cli::try_parse_from(args).unwrap().args).is_err());
    let fence = OwnerFence::acquire(&f.path).unwrap();
    let mut db = fence.open_connection().unwrap();
    assert_eq!(stored(&mut db, &s), before);
    assert!(s.stage().unwrap().path().exists());
}
#[test]
#[ignore = "explicit same-source stock CLI empty discard; requires FERROC_TEST_BINARY"]
fn stock_cli_discards_empty_bound_stage_and_rejects_replay() {
    let f = Fixture::new();
    let (old, db, s) = f.reserve(true, 4096);
    let owner = old.owner();
    drop(db);
    drop(old);
    let binary = std::env::var_os("FERROC_TEST_BINARY").expect("same-source CLI");
    let mut args = cli_args(&f, &s, owner);
    args.remove(0);
    args.insert(0, "fleet-release".into());
    args.splice(
        0..0,
        [
            "--no-transfers".into(),
            "--allow-dir".into(),
            f.root.display().to_string(),
        ],
    );
    let out = std::process::Command::new(&binary)
        .args(&args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["recordedBytes"], 0);
    assert_eq!(v["recordedSlots"], 0);
    assert!(!s.stage().unwrap().path().exists());
    let replay = std::process::Command::new(&binary)
        .args(&args)
        .output()
        .unwrap();
    assert!(!replay.status.success());
    println!("EMPTY_DISCARD_STOCK={v}");
}
