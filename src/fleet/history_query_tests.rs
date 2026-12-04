use super::*;
#[path = "history_query_resolver_tests.rs"]
pub(crate) mod resolver_tests;

#[test]
fn dropped_runtime_cannot_be_replaced_under_an_idle_query_owner() {
    let mut f = Fixture::new();
    let (pending, _) = f.approve_a().begin_source().unwrap();
    let other = Arc::new(Runtime::new(
        Policy::new(vec![f._tmp.path().to_path_buf()], false).unwrap(),
    ));
    let original = std::mem::replace(&mut f.ra, other);
    assert_eq!(Arc::strong_count(&original), 1);
    drop(original);
    assert!(!f.a.control.state.lock().unwrap().closed);
    assert!(pending.offer().is_err());
    f.no_target_io();
}
#[test]
fn source_history_hardlink_refuses_without_mutating_recorded_db() {
    let f = Fixture::new();
    let alias = f.db.with_file_name("alias.db");
    fs::hard_link(&f.db, &alias).unwrap();
    let before = f.source_bytes();
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.db)
        )
        .is_err()
    );
    assert_eq!(before, f.source_bytes());
    assert_eq!(before, fs::read(alias).unwrap());
}

#[test]
fn preparatory_lookups_and_crypto_share_one_four_slot_budget() {
    let f = Fixture::new();
    let l1 = f.a.control.begin_lookup().unwrap();
    let l2 = f.a.control.begin_lookup().unwrap();
    let l3 = f.a.control.begin_lookup().unwrap();
    let approval = f.approve_a();
    assert!(
        f.a.control.begin_lookup().is_err(),
        "three preparations plus one admitted owner already fill four slots"
    );
    let before = f.source_bytes();
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.db)
        )
        .is_err()
    );
    assert_eq!(before, f.source_bytes());
    drop((l1, l2, l3, approval));
    let t1 = f.b.control.begin_lookup().unwrap();
    let t2 = f.b.control.begin_lookup().unwrap();
    let t3 = f.b.control.begin_lookup().unwrap();
    let t4 = f.b.control.begin_lookup().unwrap();
    assert!(
        f.b.approve_target(f.job.clone(), &f.target).is_err(),
        "target approval cannot bypass pending preparation slots"
    );
    drop((t1, t2, t3, t4));
    assert!(f.a.control.state.lock().unwrap().lookups == 0);
    assert!(f.b.control.state.lock().unwrap().lookups == 0);
}

#[test]
fn lookup_reservation_shares_four_slots_and_handoff_does_not_double_allocate() {
    let f = Fixture::new();
    let holds = (0..3)
        .map(|_| f.a.control.begin_lookup().unwrap())
        .collect::<Vec<_>>();
    let approval = f.approve_a();
    {
        let s = f.a.control.state.lock().unwrap();
        assert_eq!(s.lookups, 3);
        assert_eq!(s.entries.iter().filter(|e| e.active).count(), 1);
    }
    assert!(
        f.a.control.begin_lookup().is_err(),
        "three accepted lookups plus one owner must exhaust the same four-slot budget"
    );
    drop(approval);
    drop(holds);
    assert!(f.a.control.begin_lookup().is_ok());
    f.no_target_io();
}
use crate::{
    config::Policy,
    fleet::{
        identity::{PeerApproval, Protection, make_directory, new_private},
        job::{JOB_VERSION, RoutePolicy},
        source_task_journal::SourceTaskJournal,
        transfer_tasks::{TaskObservationScope, TaskPhase, TaskSnapshot},
    },
};
use rusqlite::Connection;
use std::fs;
use tempfile::TempDir;

struct Fixture {
    a: HistoryQueryScope,
    b: HistoryQueryScope,
    ra: Arc<Runtime>,
    rb: Arc<Runtime>,
    ia: Arc<IdentityStore>,
    ib: Arc<IdentityStore>,
    af: Fingerprint,
    bf: Fingerprint,
    job: JobSpec,
    db: PathBuf,
    target: PathBuf,
    task: Uuid,
    _tmp: TempDir,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let fleet = Uuid::new_v4();
        let ia = Arc::new(
            IdentityStore::create(
                &tmp.path().join("identity-a"),
                Protection::supplied_key(Zeroizing::new([0x41; 32])).unwrap(),
                fleet,
                "a",
            )
            .unwrap(),
        );
        let ib = Arc::new(
            IdentityStore::create(
                &tmp.path().join("identity-b"),
                Protection::supplied_key(Zeroizing::new([0x42; 32])).unwrap(),
                fleet,
                "b",
            )
            .unwrap(),
        );
        let ak = ia.create_identity().unwrap();
        let bk = ib.create_identity().unwrap();
        let af = ia.local_fingerprint().unwrap();
        let bf = ib.local_fingerprint().unwrap();
        ia.enroll_peer(
            PeerApproval::verify(fleet, "b", bk.public(), &bf).unwrap(),
            "peer-b",
            1,
        )
        .unwrap();
        ib.enroll_peer(
            PeerApproval::verify(fleet, "a", ak.public(), &af).unwrap(),
            "peer-a",
            1,
        )
        .unwrap();
        ia.set_peer_endpoint("b", EndpointSlot::Primary, "https://relay.example", &bf)
            .unwrap();
        ib.set_peer_endpoint("a", EndpointSlot::Primary, "https://relay.example", &af)
            .unwrap();
        let mut pa = Policy::new(vec![tmp.path().to_path_buf()], false).unwrap();
        pa.allow_transfers = false;
        let ra = Arc::new(Runtime::new(pa.clone()));
        let rb = Arc::new(Runtime::new(pa));
        let a = ra
            .open_fleet_history_queries(
                ia.clone(),
                HistoryQueryPeer {
                    device: "b".into(),
                    fingerprint: bf.clone(),
                    slot: EndpointSlot::Primary,
                },
            )
            .unwrap();
        let b = rb
            .open_fleet_history_queries(
                ib.clone(),
                HistoryQueryPeer {
                    device: "a".into(),
                    fingerprint: af.clone(),
                    slot: EndpointSlot::Primary,
                },
            )
            .unwrap();
        let job = JobSpec {
            version: JOB_VERSION,
            fleet_id: fleet,
            source_device: device_digest("a").unwrap(),
            target_device: device_digest("b").unwrap(),
            transfer_id: Uuid::new_v4(),
            file_id: Uuid::new_v4(),
            source_path: tmp
                .path()
                .join("source-no-longer-present.bin")
                .to_str()
                .unwrap()
                .into(),
            destination_path: tmp
                .path()
                .join("target-never-created.bin")
                .to_str()
                .unwrap()
                .into(),
            bytes_total: 3,
            sha256: Sha256::digest(b"abc").into(),
            overwrite: false,
            pre_image_sha256: None,
            route: RoutePolicy::RelayOnly,
            deadline_ms: 1,
            idempotency_key: "historical-query-test".into(),
        };
        let dir = tmp.path().join("private-source");
        make_directory(&dir).unwrap();
        let db = dir.join("source.db");
        drop(new_private(&db).unwrap());
        drop(Connection::open(&db).unwrap());
        let task = Uuid::new_v4();
        let journal = SourceTaskJournal::open(&db).unwrap();
        journal
            .record(&task_snapshot(task, &job), job.digest().unwrap())
            .unwrap();
        drop(journal);
        let target = tmp.path().join("target-host-not-opened.db");
        Self {
            a,
            b,
            ra,
            rb,
            ia,
            ib,
            af,
            bf,
            job,
            db,
            target,
            task,
            _tmp: tmp,
        }
    }
    fn approve_a(&self) -> HistoryQueryApproval {
        self.a
            .approve_source(
                self.job.clone(),
                HistoryTaskSelector::Task(self.task),
                HistorySource::Existing(&self.db),
            )
            .unwrap()
    }
    fn approve_b(&self) -> HistoryQueryApproval {
        self.b
            .approve_target(self.job.clone(), &self.target)
            .unwrap()
    }
    fn pair(&self) -> (PendingHistorySource, PendingHistoryTarget, HistoryChallenge) {
        let (a, o) = self.approve_a().begin_source().unwrap();
        let (b, c) = self
            .approve_b()
            .accept_offer(HistoryOffer::decode(&o.encode().unwrap()).unwrap())
            .unwrap();
        (a, b, c)
    }
    fn ticket(&self) -> (AwaitingHistoryResult, TargetHistoryReadTicket) {
        let (a, b, c) = self.pair();
        let (a, confirm) = a
            .confirm(HistoryChallenge::decode(&c.encode().unwrap()).unwrap())
            .unwrap();
        let b = b
            .confirm(HistoryConfirm::decode(&confirm.encode().unwrap()).unwrap())
            .unwrap();
        (a, b)
    }
    fn source_bytes(&self) -> Vec<u8> {
        fs::read(&self.db).unwrap()
    }
    fn no_target_io(&self) {
        assert!(!self.target.exists());
        assert!(!Path::new(&self.job.source_path).exists());
        assert!(!Path::new(&self.job.destination_path).exists());
    }
    fn old_endpoint(&self) {
        self.ia
            .set_peer_endpoint(
                "b",
                EndpointSlot::Primary,
                "https://relay.example",
                &self.bf,
            )
            .unwrap();
    }
}
fn task_snapshot(id: Uuid, j: &JobSpec) -> TaskSnapshot {
    TaskSnapshot {
        id,
        observation_scope: TaskObservationScope::CurrentRuntime,
        transfer_id: j.transfer_id,
        file_id: j.file_id,
        phase: TaskPhase::Queued,
        planned_bytes: j.bytes_total,
        encoded_bytes: None,
        peer_reported_coverage_bytes: None,
        peer_reported_committed_bytes: None,
        peer_observation: None,
        peer_stop_observation: None,
        failure: None,
        remote_cleanup_confirmed: false,
        source_history: None,
    }
}
#[test]
fn actual_fenced_source_to_four_crypto_messages_is_unresolved_and_target_untouched() {
    let f = Fixture::new();
    let before = f.source_bytes();
    let (a, b) = f.ticket();
    let d = b.description().unwrap();
    assert_eq!(d.job(), &f.job);
    assert_eq!(d.database(), f.target);
    let reply = b
        .finish_unresolved(HistoryQueryUnresolved::ResolverUnavailable)
        .unwrap();
    let raw = reply.message().unwrap().encode().unwrap();
    let result = a.accept(HistoryResult::decode(&raw).unwrap()).unwrap();
    assert_eq!(
        result.observation().unresolved(),
        Some(HistoryQueryUnresolved::ResolverUnavailable)
    );
    assert!(result.observation().target_history().is_none());
    assert_eq!(
        result.observation().remote_ack_delivery(),
        RemoteAckDelivery::Unknown
    );
    assert!(
        result
            .accept_duplicate(&HistoryResult::decode(&raw).unwrap())
            .is_ok()
    );
    assert_eq!(before, f.source_bytes());
    f.no_target_io();
}
#[test]
fn expired_original_job_and_transfers_off_do_not_create_data_authority() {
    let f = Fixture::new();
    assert_eq!(f.job.deadline_ms, 1);
    assert!(!f.ra.policy.allow_transfers);
    assert!(f.approve_a().source_history_revision().is_some());
    assert!(f.ra.fleet_mcp().unwrap().is_none());
    assert!(f.ra.fleet_tasks().unwrap().is_none());
    assert!(f.ra.fleet_setup().unwrap().is_none());
    assert_eq!(f.ra.tools_for().unwrap().len(), 25);
    f.no_target_io();
}
#[test]
fn source_approval_requires_exact_original_job_and_real_history() {
    let f = Fixture::new();
    let before = f.source_bytes();
    for i in 0..7 {
        let mut j = f.job.clone();
        match i {
            0 => j.file_id = Uuid::new_v4(),
            1 => j.bytes_total += 1,
            2 => j.sha256 = [9; 32],
            3 => j.idempotency_key = "changed".into(),
            4 => j.target_device = [8; 32],
            5 => j.source_path = f._tmp.path().join("other").to_str().unwrap().into(),
            _ => j.fleet_id = Uuid::new_v4(),
        };
        assert!(
            f.a.approve_source(
                j,
                HistoryTaskSelector::Task(f.task),
                HistorySource::Existing(&f.db)
            )
            .is_err()
        );
    }
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(Uuid::new_v4()),
            HistorySource::Existing(&f.db)
        )
        .is_err()
    );
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(Uuid::nil()),
            HistorySource::Existing(&f.db)
        )
        .is_err()
    );
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::CurrentRuntime
        )
        .is_err()
    );
    assert_eq!(before, f.source_bytes());
    f.no_target_io();
}
#[test]
fn stable_source_job_selector_rejects_ambiguity_not_pick_one() {
    let f = Fixture::new();
    let selector = HistoryTaskSelector::Job {
        transfer_id: f.job.transfer_id,
        file_id: f.job.file_id,
    };
    assert!(
        f.a.approve_source(f.job.clone(), selector, HistorySource::Existing(&f.db))
            .is_ok()
    );
    let db = SourceTaskJournal::open(&f.db).unwrap();
    db.record(
        &task_snapshot(Uuid::new_v4(), &f.job),
        f.job.digest().unwrap(),
    )
    .unwrap();
    drop(db);
    assert!(
        f.a.approve_source(f.job.clone(), selector, HistorySource::Existing(&f.db))
            .is_err()
    );
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.db)
        )
        .is_ok()
    );
}
#[test]
fn cold_query_does_not_initialize_missing_empty_or_future_schema() {
    let f = Fixture::new();
    let missing = f.db.with_file_name("missing.db");
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&missing)
        )
        .is_err()
    );
    assert!(!missing.exists());
    let empty = f.db.with_file_name("empty.db");
    drop(new_private(&empty).unwrap());
    drop(Connection::open(&empty).unwrap());
    let before = fs::read(&empty).unwrap();
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&empty)
        )
        .is_err()
    );
    assert_eq!(before, fs::read(&empty).unwrap());
    let c = Connection::open(&f.db).unwrap();
    c.execute("UPDATE ferroc_source_task_meta_v1 SET schema_version=3", [])
        .unwrap();
    drop(c);
    let before = f.source_bytes();
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.db)
        )
        .is_err()
    );
    assert_eq!(before, f.source_bytes());
}
#[test]
fn cold_query_preserves_delete_journal_mode_and_all_rows() {
    let f = Fixture::new();
    let c = Connection::open(&f.db).unwrap();
    c.execute_batch("PRAGMA journal_mode=DELETE;").unwrap();
    drop(c);
    let before = f.source_bytes();
    drop(f.approve_a());
    assert_eq!(before, f.source_bytes());
    let c = Connection::open(&f.db).unwrap();
    assert_eq!(
        c.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "delete"
    );
}
#[test]
fn independent_fence_is_not_stolen_for_history_query() {
    let f = Fixture::new();
    let held = SourceTaskJournal::open(&f.db).unwrap();
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.db)
        )
        .is_err()
    );
    assert!(
        held.read_history_query(HistoryTaskSelector::Task(f.task))
            .is_ok()
    );
    drop(held);
    drop(f.approve_a());
}
#[test]
fn same_owner_query_reads_while_wal_writer_and_restores_busy_timeout() {
    let f = Fixture::new();
    let db = SourceTaskJournal::open(&f.db).unwrap();
    let writer = Connection::open(&f.db).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let before = Instant::now();
    let h = db
        .read_history_query(HistoryTaskSelector::Task(f.task))
        .unwrap();
    assert!(before.elapsed() < Duration::from_secs(2));
    assert_eq!(h.phase, TaskPhase::Queued);
    let timeout = db.history_query_busy_timeout_for_test().unwrap();
    assert_eq!(timeout, 5000);
    writer.execute_batch("ROLLBACK").unwrap();
}
#[test]
fn oversized_or_corrupt_source_body_rejects_and_restores_timeout() {
    let f = Fixture::new();
    let c = Connection::open(&f.db).unwrap();
    c.execute("UPDATE ferroc_source_tasks_v1 SET body=zeroblob(32769)", [])
        .unwrap();
    drop(c);
    let before = f.source_bytes();
    assert!(
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.db)
        )
        .is_err()
    );
    assert_eq!(before, f.source_bytes());
    let held = SourceTaskJournal::open(&f.db).unwrap();
    assert!(
        held.read_history_query(HistoryTaskSelector::Task(f.task))
            .is_err()
    );
    assert_eq!(held.history_query_busy_timeout_for_test().unwrap(), 5000);
}
#[test]
fn target_approval_is_local_descriptor_only_and_role_is_not_interchangeable() {
    let f = Fixture::new();
    assert!(f.approve_b().begin_source().is_err());
    assert!(f.a.approve_target(f.job.clone(), &f.target).is_err());
    assert!(
        f.b.approve_target(f.job.clone(), Path::new("relative.db"))
            .is_err()
    );
    let (_a, o) = f.approve_a().begin_source().unwrap();
    assert!(f.approve_a().accept_offer(o).is_err());
    f.no_target_io();
}
#[test]
fn messages_have_no_paths_db_grants_clock_or_profile_authority() {
    let f = Fixture::new();
    let (_a, o) = f.approve_a().begin_source().unwrap();
    let raw = o.encode().unwrap();
    let text = String::from_utf8(raw.clone()).unwrap();
    assert!(
        !text.contains(&f.job.source_path)
            && !text.contains(&f.job.destination_path)
            && !text.contains("deadline")
            && !text.contains("grant")
            && !text.contains("profile")
    );
    for extra in ["hostDb", "clock", "grant", "profile"] {
        let mut v: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        v[extra] = serde_json::json!("forged");
        assert!(HistoryOffer::decode(&serde_json::to_vec(&v).unwrap()).is_err());
    }
    assert!(HistoryOffer::decode(&vec![b' '; MAX_HISTORY_QUERY_MESSAGE + 1]).is_err());
    assert!(HistoryResult::decode(&vec![b' '; MAX_HISTORY_QUERY_MESSAGE + 1]).is_err());
}
#[test]
fn invalid_signature_keys_context_and_scope_cannot_enter_target_owner() {
    let f = Fixture::new();
    let (_a, o) = f.approve_a().begin_source().unwrap();
    for i in 0..6 {
        let mut x = o.clone();
        match i {
            0 => x.signature[0] ^= 1,
            1 => x.context.job_digest[0] ^= 1,
            2 => x.context.file = Uuid::new_v4(),
            3 => x.source_identity = x.target_identity,
            4 => x.source_scope = f.b.scope(),
            _ => x.version += 1,
        };
        assert!(f.approve_b().accept_offer(x).is_err());
    }
    f.no_target_io();
}
#[test]
fn same_active_scope_retransmits_cached_bytes_and_rejects_new_owner_replay() {
    let f = Fixture::new();
    let (a, o) = f.approve_a().begin_source().unwrap();
    assert_eq!(o.encode().unwrap(), a.offer().unwrap().encode().unwrap());
    let (b, c) = f.approve_b().accept_offer(o.clone()).unwrap();
    assert!(f.approve_b().accept_offer(o).is_err());
    assert_eq!(
        c.encode().unwrap(),
        b.challenge().unwrap().encode().unwrap()
    );
    let (a, confirm) = a.confirm(c).unwrap();
    assert_eq!(
        confirm.encode().unwrap(),
        a.confirmation().unwrap().encode().unwrap()
    );
    let reply = b
        .confirm(confirm)
        .unwrap()
        .finish_unresolved(HistoryQueryUnresolved::Unavailable)
        .unwrap();
    assert_eq!(
        reply.message().unwrap().encode().unwrap(),
        reply.message().unwrap().encode().unwrap()
    );
    let m = reply.message().unwrap();
    let completed = a.accept(m.clone()).unwrap();
    assert!(completed.accept_duplicate(&m).is_ok());
    let mut altered = m;
    altered.ciphertext[0] ^= 1;
    assert!(completed.accept_duplicate(&altered).is_err());
    assert!(completed.observation().unresolved().is_some());
}
#[test]
fn challenge_and_confirm_cannot_cross_two_concurrent_rounds() {
    let f = Fixture::new();
    let (a1, b1, c1) = f.pair();
    let (a2, b2, c2) = f.pair();
    assert!(a1.confirm(c2).is_err());
    assert!(a2.confirm(c1).is_err());
    let (a3, b3, c3) = f.pair();
    drop(b3);
    let (_a3, confirm) = a3.confirm(c3).unwrap();
    assert!(b2.confirm(confirm.clone()).is_err());
    assert!(b1.confirm(confirm).is_err());
}
#[test]
fn noncontributory_ephemeral_is_rejected_before_a_read_ticket() {
    let f = Fixture::new();
    let (a, mut offer) = f.approve_a().begin_source().unwrap();
    offer.source_ephemeral = [0; 32];
    offer.source_ephemeral[0] = 1;
    offer.signature =
        f.ia.load_identity()
            .unwrap()
            .sign_history_query_message(&SigningMessage::Offer(&offer))
            .unwrap()
            .to_vec();
    let (b, c) = f.approve_b().accept_offer(offer.clone()).unwrap();
    let forged = HistoryConfirm {
        version: HISTORY_QUERY_VERSION,
        challenge_digest: c.digest(&offer).unwrap(),
        ciphertext: vec![0; read_command(HISTORY_QUERY_VERSION).unwrap().len() + 16],
    };
    assert!(b.confirm(forged).is_err());
    drop(a);
    f.no_target_io();
}
#[test]
fn endpoint_drift_faults_only_original_owner_and_cannot_be_restored() {
    let f = Fixture::new();
    let (a, _) = f.approve_a().begin_source().unwrap();
    f.ia.set_peer_endpoint("b", EndpointSlot::Primary, "https://changed.example", &f.bf)
        .unwrap();
    assert!(a.offer().is_err());
    f.old_endpoint();
    assert!(a.offer().is_err());
    drop(a);
    assert!(f.approve_a().begin_source().is_ok());
}
#[test]
fn revoked_peer_blocks_target_ticket_and_never_touches_targetdb() {
    let f = Fixture::new();
    let (_a, ticket) = f.ticket();
    f.ib.revoke_peer("a", &f.af).unwrap();
    assert!(ticket.description().is_err());
    assert!(
        ticket
            .finish_unresolved(HistoryQueryUnresolved::Unavailable)
            .is_err()
    );
    f.no_target_io();
}
#[test]
fn monotonic_expiry_is_fixed_and_a_faulted_owner_does_not_revive() {
    let f = Fixture::new();
    let (mut a, _) = f.approve_a().begin_source().unwrap();
    a.approval.slot.until = Instant::now() - Duration::from_millis(1);
    assert!(a.offer().is_err());
    a.approval.slot.until = Instant::now() + BUDGET;
    assert!(a.offer().is_err());
}
#[test]
fn native_capacity_is_four_active_and_sixty_four_spent_without_eviction() {
    let f = Fixture::new();
    let mut owners = vec![];
    for _ in 0..4 {
        owners.push(f.approve_b());
    }
    assert!(f.b.approve_target(f.job.clone(), &f.target).is_err());
    drop(owners);
    for _ in 4..64 {
        drop(f.approve_b());
    }
    assert!(f.b.approve_target(f.job.clone(), &f.target).is_err());
    assert_eq!(f.b.control.state.lock().unwrap().entries.len(), 64);
}
#[test]
fn closing_scope_does_not_replace_idle_owner_or_resurrect_old_approvals() {
    let f = Fixture::new();
    let approval = f.approve_b();
    f.b.close().unwrap();
    let peer = HistoryQueryPeer {
        device: "a".into(),
        fingerprint: f.af.clone(),
        slot: EndpointSlot::Primary,
    };
    assert!(
        f.rb.open_fleet_history_queries(f.ib.clone(), peer.clone())
            .is_err()
    );
    assert!(approval.begin_source().is_err());
    let new = f.rb.open_fleet_history_queries(f.ib.clone(), peer).unwrap();
    assert_ne!(new.scope(), f.b.scope());
    assert!(f.b.approve_target(f.job.clone(), &f.target).is_err());
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_stop_drains_accepted_lookup_but_not_idle_crypto_owner() {
    let f = Fixture::new();
    let (a, _) = f.approve_a().begin_source().unwrap();
    let lookup = f.a.control.begin_lookup().unwrap();
    let r = f.ra.clone();
    let stopped = tokio::spawn(async move { r.shutdown_fleet_host().await });
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if f.ra.fleet_history_guard().is_err() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!stopped.is_finished());
    assert!(a.offer().is_err());
    drop(lookup);
    tokio::time::timeout(Duration::from_secs(2), stopped)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    drop(a);
    f.no_target_io();
}
#[test]
fn authenticated_bad_result_semantics_do_not_become_receipt_or_data_completion() {
    let f = Fixture::new();
    let (a, ticket) = f.ticket();
    let body = synthetic_history(&f, true);
    let plain = serde_json::to_vec(&ResultBody::TargetHistory(body)).unwrap();
    let cipher = seal(
        &ticket.result_key,
        &aad(2, &ticket.offer, &ticket.challenge).unwrap(),
        &plain,
    )
    .unwrap();
    let m = HistoryResult {
        version: HISTORY_QUERY_VERSION,
        challenge_digest: ticket.challenge.digest(&ticket.offer).unwrap(),
        ciphertext: cipher,
    };
    assert!(a.accept(m).is_err());
    f.no_target_io();
}
fn synthetic_history(f: &Fixture, bad: bool) -> LocalTargetHistory {
    serde_json::from_value(serde_json::json!({"jobKey":JobKey::from_job(&f.job),"jobDigest":f.job.digest().unwrap(),"phase":"commitUnknown","targetSettledLocally":true,"receipt":{"receiptId":Uuid::new_v4(),"size":if bad{4}else{3},"sha256":f.job.sha256,"parentDurability":"unsupported"},"remoteAckDelivery":"unknown"})).unwrap()
}
#[test]
fn synthetic_history_crypto_fixture_is_not_target_io_or_commit_ack() {
    let f = Fixture::new();
    let before = f.source_bytes();
    let (a, ticket) = f.ticket();
    let reply = ticket
        .finish(ResultBody::TargetHistory(synthetic_history(&f, false)))
        .unwrap();
    let done = a.accept(reply.message().unwrap()).unwrap();
    let observation = done.observation();
    assert_eq!(
        observation.target_history().unwrap().phase(),
        crate::fleet::state::Phase::CommitUnknown
    );
    assert!(observation.target_history().unwrap().receipt().is_some());
    assert_eq!(
        observation.remote_ack_delivery(),
        RemoteAckDelivery::Unknown
    );
    assert_eq!(before, f.source_bytes());
    f.no_target_io();
}
#[test]
fn second_scope_and_closed_scope_cannot_revive_crypto() {
    let f = Fixture::new();
    assert!(
        f.ra.open_fleet_history_queries(
            f.ia.clone(),
            HistoryQueryPeer {
                device: "b".into(),
                fingerprint: f.bf.clone(),
                slot: EndpointSlot::Primary
            }
        )
        .is_err()
    );
    let (a, _) = f.approve_a().begin_source().unwrap();
    f.a.close().unwrap();
    assert!(a.offer().is_err());
}
fn consumption_ticket(f: &Fixture) -> (AwaitingHistoryResult, TargetHistoryReadTicket) {
    let (source, offer) = f.approve_a().begin_source_with_consumption().unwrap();
    let (target, challenge) = f
        .approve_b()
        .accept_offer_with_consumption(HistoryOffer::decode(&offer.encode().unwrap()).unwrap())
        .unwrap();
    let (source, confirm) = source
        .confirm(HistoryChallenge::decode(&challenge.encode().unwrap()).unwrap())
        .unwrap();
    let target = target
        .confirm(HistoryConfirm::decode(&confirm.encode().unwrap()).unwrap())
        .unwrap();
    (source, target)
}

#[test]
fn consumption_mode_refuses_signed_other_version_and_signed_offer_downgrade() {
    let f = Fixture::new();
    let (_, legacy) = f.approve_a().begin_source().unwrap();
    assert!(f.approve_b().accept_offer_with_consumption(legacy).is_err());
    let (_, mut offer) = f.approve_a().begin_source_with_consumption().unwrap();
    assert!(f.approve_b().accept_offer(offer.clone()).is_err());
    offer.version = HISTORY_QUERY_VERSION;
    assert!(f.approve_b().accept_offer(offer).is_err());
    let (source, target) = f.ticket();
    let reply = target
        .finish_unresolved(HistoryQueryUnresolved::Unavailable)
        .unwrap();
    assert!(
        source
            .accept(reply.message().unwrap())
            .unwrap()
            .consumption_proof()
            .unwrap()
            .is_none()
    );
    assert!(
        reply
            .verify_consumption(&HistoryConsumptionProof::decode(&[0; 64]).unwrap())
            .is_err()
    );
    f.no_target_io();
}

#[test]
fn consumption_mode_rejects_mixed_challenge_confirm_and_result_versions() {
    let f = Fixture::new();
    let (a, o) = f.approve_a().begin_source_with_consumption().unwrap();
    let (_, mut c) = f.approve_b().accept_offer_with_consumption(o).unwrap();
    c.version = HISTORY_QUERY_VERSION;
    assert!(a.confirm(c).is_err());

    let f = Fixture::new();
    let (a, o) = f.approve_a().begin_source_with_consumption().unwrap();
    let (b, c) = f.approve_b().accept_offer_with_consumption(o).unwrap();
    let (_, mut c) = a.confirm(c).unwrap();
    c.version = HISTORY_QUERY_VERSION;
    assert!(b.confirm(c).is_err());

    let f = Fixture::new();
    let (a, b) = consumption_ticket(&f);
    let mut m = b
        .finish_unresolved(HistoryQueryUnresolved::Unavailable)
        .unwrap()
        .message()
        .unwrap();
    m.version = HISTORY_QUERY_VERSION;
    assert!(a.accept(m).is_err());
    f.no_target_io();
}

#[test]
fn consumption_proof_binds_original_result_and_requires_live_target_approval() {
    let f = Fixture::new();
    let (a, b) = consumption_ticket(&f);
    let (other_a, other_b) = consumption_ticket(&f);
    let b = b
        .finish_unresolved(HistoryQueryUnresolved::Unavailable)
        .unwrap();
    let other_b = other_b
        .finish_unresolved(HistoryQueryUnresolved::Unavailable)
        .unwrap();
    let got = a.accept(b.message().unwrap()).unwrap();
    let proof = got.consumption_proof().unwrap().unwrap();
    let other = other_a.accept(other_b.message().unwrap()).unwrap();
    assert_ne!(
        proof.encode(),
        other.consumption_proof().unwrap().unwrap().encode()
    );
    assert!(other_b.verify_consumption(&proof).is_err());
    f.ib.revoke_peer("a", &f.af).unwrap();
    assert!(b.verify_consumption(&proof).is_err());
    f.no_target_io();
}

#[test]
fn consumption_signature_rejects_wrong_nonce_digest_target_role_and_bad_lengths() {
    for mutation in ["nonce", "signature"] {
        let f = Fixture::new();
        let (a, b) = consumption_ticket(&f);
        let reply = b
            .finish_unresolved(HistoryQueryUnresolved::Unavailable)
            .unwrap();
        let m = reply.message().unwrap();
        let fake = ResultAcceptance::new(&a.offer, &m, &[0x71; 32]).unwrap();
        let role = SigningMessage::ResultAccepted(&fake);
        assert!(
            f.ib.load_identity()
                .unwrap()
                .sign_history_query_message(&role)
                .is_err()
        );
        let bad = if mutation == "nonce" {
            HistoryConsumptionProof(
                f.ia.load_identity()
                    .unwrap()
                    .sign_history_query_message(&role)
                    .unwrap(),
            )
        } else {
            let mut raw = a
                .accept(m)
                .unwrap()
                .consumption_proof()
                .unwrap()
                .unwrap()
                .encode();
            raw[0] ^= 1;
            HistoryConsumptionProof::decode(&raw).unwrap()
        };
        assert!(reply.verify_consumption(&bad).is_err());
    }
    for n in [0, 63, 65, MAX_HISTORY_QUERY_MESSAGE] {
        assert!(HistoryConsumptionProof::decode(&vec![0; n]).is_err());
    }
}

#[test]
fn consumption_mode_rejects_authenticated_result_without_a_challenge() {
    let f = Fixture::new();
    let (a, _) = consumption_ticket(&f);
    let message = HistoryResult {
        version: HISTORY_QUERY_ACCEPTANCE_VERSION,
        challenge_digest: a.challenge.digest(&a.offer).unwrap(),
        ciphertext: seal(
            &a.result_key,
            &aad(2, &a.offer, &a.challenge).unwrap(),
            b"{}",
        )
        .unwrap(),
    };
    assert!(a.accept(message).is_err());
    f.no_target_io();
}

#[test]
fn public_cfg_test_history_oracle_exports_closed_domains_and_aead() {
    export_history_oracle(HISTORY_QUERY_VERSION, "FERROC_HISTORY_QUERY_ORACLE_OUTPUT");
}

#[test]
fn public_cfg_test_history_consumption_oracle_exports_v2_proof() {
    export_history_oracle(
        HISTORY_QUERY_ACCEPTANCE_VERSION,
        "FERROC_HISTORY_CONSUMPTION_ORACLE_OUTPUT",
    );
}

fn export_history_oracle(version: u16, output_env: &str) {
    let f = Fixture::new();
    let before = f.source_bytes();
    let (a, o) = f
        .approve_a()
        .begin_source_with(QuerySecret(Zeroizing::new([0x11; 32])), version)
        .unwrap();
    let (b, c) = f
        .approve_b()
        .accept_offer_with(
            o.clone(),
            QuerySecret(Zeroizing::new([0x22; 32])),
            [0x33; 32],
            version,
        )
        .unwrap();
    let (a, confirm) = a.confirm(c.clone()).unwrap();
    let ticket = b.confirm(confirm.clone()).unwrap();
    let reply = ticket
        .finish_unresolved(HistoryQueryUnresolved::ResolverUnavailable)
        .unwrap();
    let result = reply.message().unwrap();
    let acceptance_nonce = if version == HISTORY_QUERY_ACCEPTANCE_VERSION {
        let plaintext = open(
            &a.result_key,
            &aad(2, &a.offer, &a.challenge).unwrap(),
            &result.ciphertext,
        )
        .unwrap();
        Some(plaintext[..32].to_vec())
    } else {
        None
    };
    let accepted = a.accept(result.clone()).unwrap();
    assert!(accepted.observation().target_history().is_none());
    let hex = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let mut output = serde_json::json!({"version":version,"warning":"PUBLIC cfg(test) ephemeral seeds; never operational keys or target IO evidence","offer":o,"challenge":c,"confirm":confirm,"result":result,"originalLocalJob":f.job,"sourceEphemeralPrivateHex":hex(&[0x11;32]),"targetEphemeralPrivateHex":hex(&[0x22;32]),"offerCanonicalHex":hex(&o.bytes().unwrap()),"challengeCanonicalHex":hex(&c.bytes(&o).unwrap()),"confirmAadHex":hex(&aad(1,&o,&c).unwrap()),"resultAadHex":hex(&aad(2,&o,&c).unwrap()),"resultPlaintext":"{\"outcome\":\"unresolved\",\"value\":\"resolverUnavailable\"}"});
    if version == HISTORY_QUERY_ACCEPTANCE_VERSION {
        output["acceptanceNonceHex"] = serde_json::json!(hex(acceptance_nonce.as_deref().unwrap()));
        let proof = accepted.consumption_proof().unwrap().unwrap();
        let raw = proof.encode();
        output["consumptionProofHex"] = serde_json::json!(hex(&raw));
        let proof = HistoryConsumptionProof::decode(&raw).unwrap();
        assert!(reply.verify_consumption(&proof).is_ok());
        f.a.close().unwrap();
        assert!(accepted.consumption_proof().is_err());
    }
    if let Some(path) = std::env::var_os(output_env) {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap();
        serde_json::to_writer_pretty(file, &output).unwrap();
    }
    assert_eq!(before, f.source_bytes());
    f.no_target_io();
}
