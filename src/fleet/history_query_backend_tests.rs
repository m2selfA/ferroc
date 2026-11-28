use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn handed_writer_keeps_backend_alive_after_all_public_handles_drop() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.a.start_source(id, f.source()).unwrap();
    let held = next(&mut f.ao).await;
    assert!(f.a.request_cancel(id).unwrap());
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if f.a.inner.state.lock().unwrap().entries[&id].worker_done {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let weak = f.a.control();
    let runtime = f.ra.clone();
    drop(f.ao);
    drop(f.a);
    assert!(
        weak.upgrade().is_some(),
        "handed-off writer lost its backend lifetime after public handles dropped"
    );
    let stopping = tokio::spawn(async move { runtime.shutdown_fleet_host().await });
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
    assert!(
        !stopping.is_finished(),
        "Runtime shutdown ignored a still-held writer"
    );
    drop(held);
    is_failure(result(rx).await);
    tokio::time::timeout(Duration::from_secs(2), stopping)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    f.b.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_five_second_write_budget_expires_without_restarting_query() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let mut rx = f.a.start_source(id, f.source()).unwrap();
    let mut item = next(&mut f.ao).await;
    item.prepare_frame().await.unwrap();
    assert_eq!(f.a.inner.write_budget, Duration::from_secs(5));
    let until = item.until;
    tokio::time::sleep_until((until + Duration::from_millis(25)).into()).await;
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if f.a.snapshot(id).unwrap().failure == Some(HistoryBackendFailure::WriteUnavailable) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        rx.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    assert!(item.report_written().is_err());
    is_failure(result(rx).await);
    assert_eq!(f.a.snapshot(id).unwrap().pending_writes, 0);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn target_peer_revocation_while_challenge_queued_prevents_handoff_and_read() {
    let mut f = Fixture::new(b"abc");
    let before = f.rows();
    let id = Uuid::new_v4();
    let a = f.a.start_source(id, f.source()).unwrap();
    let b = f.b.arm_target(id, f.target()).unwrap();
    deliver(&mut f.ao, &f.b, "a").await;
    let mut challenge = next(&mut f.bo).await;
    f.ib.revoke_peer("a", &f.af).unwrap();
    assert!(challenge.prepare_frame().await.is_err());
    drop(challenge);
    is_failure(result(b).await);
    f.a.request_cancel(id).unwrap();
    is_failure(result(a).await);
    assert_eq!(f.rows(), before);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_target_runtime_stop_drains_an_armed_owner_and_never_opens_sql() {
    let f = Fixture::new(b"abc");
    let before = f.rows();
    let id = Uuid::new_v4();
    let b = f.b.arm_target(id, f.target()).unwrap();
    f.rb.shutdown_fleet_host().await.unwrap();
    is_failure(result(b).await);
    assert_eq!(f.rows(), before);
    assert_eq!(
        f.b.snapshot(id).unwrap().phase,
        HistoryBackendPhase::Interrupted
    );
    assert!(f.b.arm_target(Uuid::new_v4(), f.source()).is_err());
    f.a.shutdown().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn outbox_drop_terminates_queued_round_and_scope_cannot_reconnect() {
    let f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.a.start_source(id, f.source()).unwrap();
    let backend = f.a.clone();
    drop(f.ao);
    is_failure(result(rx).await);
    backend.shutdown().await.unwrap();
    assert!(backend.inner.retired().unwrap());
    assert!(
        backend
            .local_scope()
            .approve_source(
                f.job.clone(),
                HistoryTaskSelector::Task(f.task),
                HistorySource::Existing(&f.source_db)
            )
            .is_err()
    );
    f.b.shutdown().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn four_armed_native_queries_refuse_fifth_without_spending_backend_id() {
    let f = Fixture::new(b"abc");
    let mut ids = Vec::new();
    let mut results = Vec::new();
    for _ in 0..4 {
        let id = Uuid::new_v4();
        results.push(f.b.arm_target(id, f.target()).unwrap());
        ids.push(id);
    }
    assert!(
        f.b.local_scope()
            .approve_target_history(f.job.clone(), &f.target_db)
            .is_err()
    );
    assert_eq!(f.b.inner.state.lock().unwrap().entries.len(), 4);
    for id in ids {
        f.b.request_cancel(id).unwrap();
    }
    for rx in results {
        is_failure(result(rx).await);
    }
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_worker_and_held_output_are_dropped_before_drain() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let mut rx = f.a.start_source(id, f.source()).unwrap();
    let held = next(&mut f.ao).await;
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = DropFlag(dropped.clone());
    // Model an actual completed blocking closure whose output is waiting in
    // a JoinHandle. Its guard must remain until the output is observed/dropped.
    {
        let mut state = f.a.inner.state.lock().unwrap();
        state.entries.get_mut(&id).unwrap().blocking += 1;
    }
    let inner = f.a.inner.clone();
    let job = tokio::task::spawn_blocking(move || BlockingValue {
        value: Some(flag),
        guard: Some(BlockingGuard { inner, id }),
    });
    tokio::time::timeout(Duration::from_secs(3), async {
        while !job.is_finished() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    f.a.request_cancel(id).unwrap();
    drop(held);
    assert!(!dropped.load(Ordering::SeqCst));
    assert_eq!(f.a.snapshot(id).unwrap().blocking, 1);
    assert!(matches!(
        rx.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    drop(job);
    is_failure(result(rx).await);
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(f.a.snapshot(id).unwrap().blocking, 0);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn full_internal_outbox_rejects_without_leaking_write_counts() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.a.start_source(id, f.source()).unwrap();
    let mut held = next(&mut f.ao).await;
    let frame = held.prepare_frame().await.unwrap();
    // This is a queue invariant control using the original owned round, not
    // eight protocol phases or a claim that ordinary four rounds produce eight.
    let mut pending_send = Vec::new();
    {
        let mut s = f.a.inner.state.lock().unwrap();
        for _ in 0..OUTBOX {
            let (tx, rx) = oneshot::channel();
            pending_send.push(rx);
            s.entries.get_mut(&id).unwrap().writes += 1;
            s.outbox.push_back(HistoryEmission {
                inner: Arc::downgrade(&f.a.inner),
                keepalive: None,
                id,
                frame: frame.clone(),
                guard: held.guard.clone(),
                until: held.until,
                prepared: false,
                written: Some(tx),
                counted: true,
            });
        }
        assert_eq!(s.entries[&id].writes, OUTBOX + 1);
    }
    let extra = f.source();
    let (p, o) = extra.begin_source().unwrap();
    assert!(
        emit(
            &f.a.inner,
            id,
            Stage::Offer,
            o.encode().unwrap(),
            p.write_guard()
        )
        .await
        .is_err()
    );
    // The first frame is already handed to the writer. The eight queued
    // frames are additional live writes, so a rejected ninth queue insertion
    // leaves OUTBOX + 1 counted writes and must not increase it further.
    assert_eq!(f.a.snapshot(id).unwrap().pending_writes, OUTBOX + 1);
    drop(p);
    f.a.request_cancel(id).unwrap();
    drop(held);
    is_failure(result(rx).await);
    assert_eq!(f.a.snapshot(id).unwrap().pending_writes, 0);
    drop(pending_send);
    f.stop().await;
}
use crate::fleet::{
    control::Receipt,
    history_query::{HistoryQueryUnresolved, HistorySource, HistoryTaskSelector, backend_fixture},
    identity::{EndpointSlot, Fingerprint, IdentityStore},
    job::JobSpec,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
struct Fixture {
    a: HistoryQueryBackend,
    b: HistoryQueryBackend,
    ao: HistoryQueryOutbox,
    bo: HistoryQueryOutbox,
    ra: Arc<Runtime>,
    rb: Arc<Runtime>,
    ia: Arc<IdentityStore>,
    ib: Arc<IdentityStore>,
    af: Fingerprint,
    bf: Fingerprint,
    job: JobSpec,
    source_db: PathBuf,
    target_db: PathBuf,
    task: Uuid,
    receipt: Receipt,
    _temp: tempfile::TempDir,
}
impl Fixture {
    fn new(data: &[u8]) -> Self {
        let f = backend_fixture(data);
        let (a, ao) = f.ra.open_fleet_history_backend(f.a).unwrap();
        let (b, bo) = f.rb.open_fleet_history_backend(f.b).unwrap();
        Self {
            a,
            b,
            ao,
            bo,
            ra: f.ra,
            rb: f.rb,
            ia: f.ia,
            ib: f.ib,
            af: f.af,
            bf: f.bf,
            job: f.job,
            source_db: f.source_db,
            target_db: f.target_db,
            task: f.task,
            receipt: f.receipt,
            _temp: f._temp,
        }
    }
    fn source(&self) -> HistoryQueryApproval {
        self.a
            .local_scope()
            .approve_source(
                self.job.clone(),
                HistoryTaskSelector::Task(self.task),
                HistorySource::Existing(&self.source_db),
            )
            .unwrap()
    }
    fn target(&self) -> HistoryQueryApproval {
        self.b
            .local_scope()
            .approve_target_history(self.job.clone(), &self.target_db)
            .unwrap()
    }
    fn rows(&self) -> Vec<(String, i64, String)> {
        let c = rusqlite::Connection::open_with_flags(
            &self.target_db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        c.prepare("SELECT k,revision,body FROM ferroc_fleet_jobs_v1 ORDER BY k")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }
    async fn stop(&self) {
        self.a.shutdown().await.unwrap();
        self.b.shutdown().await.unwrap();
    }
}
async fn next(out: &mut HistoryQueryOutbox) -> HistoryEmission {
    tokio::time::timeout(Duration::from_secs(4), out.recv())
        .await
        .unwrap()
        .unwrap()
}
async fn deliver(out: &mut HistoryQueryOutbox, to: &HistoryQueryBackend, from: &str) -> Vec<u8> {
    let mut item = next(out).await;
    let frame = item.prepare_frame().await.unwrap();
    to.receive(to.scope(), from, &frame).unwrap();
    item.report_written().unwrap();
    frame
}
async fn result(
    rx: oneshot::Receiver<Result<HistoryBackendOutcome>>,
) -> Result<HistoryBackendOutcome> {
    tokio::time::timeout(Duration::from_secs(5), rx)
        .await
        .unwrap()
        .unwrap()
}
fn is_failure(x: Result<HistoryBackendOutcome>) {
    assert!(x.is_err());
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn history_v2_missing_or_tampered_acceptance_never_completes_target() {
    for tamper in [false, true] {
        let mut f = Fixture::new(b"abc");
        let before = f.rows();
        let id = Uuid::new_v4();
        let mut source = f.a.start_source_with_consumption(id, f.source()).unwrap();
        let mut target = f.b.arm_target_with_consumption(id, f.target()).unwrap();
        assert!(f.a.start_source(Uuid::new_v4(), f.source()).is_err());
        deliver(&mut f.ao, &f.b, "a").await;
        deliver(&mut f.bo, &f.a, "b").await;
        deliver(&mut f.ao, &f.b, "a").await;
        deliver(&mut f.bo, &f.a, "b").await;
        let mut emission = next(&mut f.ao).await;
        let raw = emission.prepare_frame().await.unwrap();
        let mut envelope: Envelope = serde_json::from_slice(&raw).unwrap();
        assert_eq!(envelope.stage, Stage::Accepted);
        assert_eq!(envelope.version, HISTORY_QUERY_ACCEPTANCE_VERSION);
        assert!(matches!(
            source.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        assert!(matches!(
            target.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        if tamper {
            let mut bytes = STANDARD_NO_PAD.decode(&envelope.payload).unwrap();
            bytes[0] ^= 1;
            envelope.payload = STANDARD_NO_PAD.encode(bytes);
            f.b.receive(f.b.scope(), "a", &serde_json::to_vec(&envelope).unwrap())
                .unwrap();
        }
        emission.report_written().unwrap();
        let HistoryBackendOutcome::SourceObservation(observation) = result(source).await.unwrap()
        else {
            panic!("expected local source observation");
        };
        assert_eq!(
            observation.target_history().unwrap().receipt(),
            Some(&f.receipt)
        );
        assert_eq!(
            observation.remote_ack_delivery(),
            crate::fleet::journal::RemoteAckDelivery::Unknown
        );
        if !tamper {
            assert!(matches!(
                target.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            ));
            assert!(f.b.request_cancel(id).unwrap());
        }
        assert!(result(target).await.is_err());
        assert_eq!(f.rows(), before);
        f.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_native_result_flows_through_four_reported_adapter_messages() {
    for bytes in [vec![], b"abc".to_vec(), vec![0x52; 131073]] {
        let mut f = Fixture::new(&bytes);
        let before = f.rows();
        let source = fs::read(&f.source_db).unwrap();
        let target = fs::read(&f.job.destination_path).unwrap();
        let id = Uuid::new_v4();
        let a = f.a.start_source(id, f.source()).unwrap();
        let b = f.b.arm_target(id, f.target()).unwrap();
        let mut frames = vec![];
        frames.push(deliver(&mut f.ao, &f.b, "a").await);
        frames.push(deliver(&mut f.bo, &f.a, "b").await);
        frames.push(deliver(&mut f.ao, &f.b, "a").await);
        frames.push(deliver(&mut f.bo, &f.a, "b").await);
        let observed = match result(a).await.unwrap() {
            HistoryBackendOutcome::SourceObservation(v) => v,
            _ => panic!("source observation required"),
        };
        assert_eq!(
            observed.target_history().unwrap().receipt(),
            Some(&f.receipt)
        );
        assert_eq!(
            observed.remote_ack_delivery(),
            crate::fleet::journal::RemoteAckDelivery::Unknown
        );
        assert!(matches!(
            result(b).await.unwrap(),
            HistoryBackendOutcome::TargetReplyWritten
        ));
        assert_eq!(f.rows(), before);
        assert_eq!(fs::read(&f.source_db).unwrap(), source);
        assert_eq!(fs::read(&f.job.destination_path).unwrap(), target);
        assert_eq!(target, bytes);
        for frame in &frames {
            let text = std::str::from_utf8(frame).unwrap();
            assert!(
                !text.contains(&f.job.source_path)
                    && !text.contains(&f.job.destination_path)
                    && !text.contains(&f.receipt.receipt_id.to_string())
            );
        }
        for backend in [&f.a, &f.b] {
            let s = backend.snapshot(id).unwrap();
            assert_eq!(s.phase, HistoryBackendPhase::Finished);
            assert_eq!((s.blocking, s.pending_writes), (0, 0));
            assert_eq!(s.failure, None);
            assert!(!backend.request_cancel(id).unwrap());
        }
        f.stop().await;
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_queued_emission_is_discarded_and_releases_real_query_owner() {
    let f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.a.start_source(id, f.source()).unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if f.a.snapshot(id).unwrap().pending_writes == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(f.a.request_cancel(id).unwrap());
    // A queued frame has not been handed to any writer. Cancellation must own
    // its destruction; waiting for an absent consumer would strand shutdown.
    let done = tokio::time::timeout(Duration::from_millis(500), rx).await;
    assert!(
        done.is_ok(),
        "cancelled queued frame retained the live query owner"
    );
    is_failure(done.unwrap().unwrap());
    let s = f.a.snapshot(id).unwrap();
    assert_eq!((s.blocking, s.pending_writes), (0, 0));
    assert_eq!(s.phase, HistoryBackendPhase::Interrupted);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unreported_original_write_is_failure_not_optimistic_completion() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let mut rx = f.a.start_source(id, f.source()).unwrap();
    let mut item = next(&mut f.ao).await;
    let _ = item.prepare_frame().await.unwrap();
    assert!(matches!(
        rx.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    drop(item);
    is_failure(result(rx).await);
    assert_eq!(
        f.a.snapshot(id).unwrap().failure,
        Some(HistoryBackendFailure::WriteUnavailable)
    );
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn report_before_frame_preparation_refuses_and_closes_round() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.a.start_source(id, f.source()).unwrap();
    let item = next(&mut f.ao).await;
    assert!(item.report_written().is_err());
    is_failure(result(rx).await);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn held_writer_keeps_cancel_and_runtime_shutdown_pending_until_drop() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let mut rx = f.a.start_source(id, f.source()).unwrap();
    let mut item = next(&mut f.ao).await;
    item.prepare_frame().await.unwrap();
    assert!(f.a.request_cancel(id).unwrap());
    assert!(matches!(
        rx.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    let r = f.ra.clone();
    let stopped = tokio::spawn(async move { r.shutdown_fleet_host().await });
    tokio::task::yield_now().await;
    assert!(!stopped.is_finished());
    assert_eq!(f.a.snapshot(id).unwrap().pending_writes, 1);
    assert!(item.prepare_frame().await.is_err());
    drop(item);
    is_failure(result(rx).await);
    tokio::time::timeout(Duration::from_secs(3), stopped)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    f.b.shutdown().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_connection_scope_and_authenticated_sender_do_not_cancel_valid_round() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let a = f.a.start_source(id, f.source()).unwrap();
    let b = f.b.arm_target(id, f.target()).unwrap();
    let mut offer = next(&mut f.ao).await;
    let frame = offer.prepare_frame().await.unwrap();
    assert!(f.b.receive(Uuid::new_v4(), "a", &frame).is_err());
    assert!(f.b.receive(f.b.scope(), "foreign", &frame).is_err());
    assert_eq!(f.b.snapshot(id).unwrap().failure, None);
    f.b.receive(f.b.scope(), "a", &frame).unwrap();
    offer.report_written().unwrap();
    deliver(&mut f.bo, &f.a, "b").await;
    deliver(&mut f.ao, &f.b, "a").await;
    deliver(&mut f.bo, &f.a, "b").await;
    assert!(result(a).await.is_ok());
    assert!(result(b).await.is_ok());
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unarmed_unknown_foreign_fields_and_oversized_envelopes_cannot_import_authority() {
    let f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.b.arm_target(id, f.target()).unwrap();
    let base = serde_json::json!({"version":1,"id":id,"stage":"offer","payload":"{}"});
    for k in ["hostDb", "grant", "profile", "fromDevice", "clock"] {
        let mut x = base.clone();
        x[k] = serde_json::json!("forged");
        assert!(
            f.b.receive(f.b.scope(), "a", &serde_json::to_vec(&x).unwrap())
                .is_err()
        );
    }
    let mut unknown = base;
    unknown["id"] = serde_json::json!(Uuid::new_v4());
    assert!(
        f.b.receive(f.b.scope(), "a", &serde_json::to_vec(&unknown).unwrap())
            .is_err()
    );
    assert!(
        f.b.receive(f.b.scope(), "a", &vec![b' '; MAX_ENVELOPE + 1])
            .is_err()
    );
    assert_eq!(f.b.snapshot(id).unwrap().failure, None);
    f.b.request_cancel(id).unwrap();
    is_failure(result(rx).await);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phase_reordering_refuses_before_target_sql() {
    let f = Fixture::new(b"abc");
    let before = f.rows();
    let id = Uuid::new_v4();
    let rx = f.b.arm_target(id, f.target()).unwrap();
    let frame = serde_json::to_vec(&Envelope {
        version: 1,
        id,
        stage: Stage::Confirm,
        payload: "{}".into(),
    })
    .unwrap();
    assert!(f.b.receive(f.b.scope(), "a", &frame).is_err());
    is_failure(result(rx).await);
    assert_eq!(f.rows(), before);
    assert_eq!(
        f.b.snapshot(id).unwrap().failure,
        Some(HistoryBackendFailure::Protocol)
    );
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_native_scope_and_role_cannot_start_or_refresh_original_deadline() {
    let f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    assert!(f.a.start_source(id, f.target()).is_err());
    assert!(f.b.arm_target(id, f.source()).is_err());
    let local = f.source();
    let original = local
        .backend_admission(f.a.local_scope(), Direction::SourceToTarget)
        .unwrap()
        .0;
    let rx = f.a.start_source(id, local).unwrap();
    assert_eq!(f.a.inner.state.lock().unwrap().entries[&id].until, original);
    assert!(f.a.start_source(id, f.source()).is_err());
    f.a.request_cancel(id).unwrap();
    is_failure(result(rx).await);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn endpoint_drift_after_queuing_prevents_original_frame_handoff() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.a.start_source(id, f.source()).unwrap();
    let mut item = next(&mut f.ao).await;
    f.ia.set_peer_endpoint("b", EndpointSlot::Primary, "https://changed.example", &f.bf)
        .unwrap();
    assert!(item.prepare_frame().await.is_err());
    drop(item);
    is_failure(result(rx).await);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn target_resolver_uses_current_database_and_unavailable_is_not_settlement() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let a = f.a.start_source(id, f.source()).unwrap();
    let b = f.b.arm_target(id, f.target()).unwrap();
    deliver(&mut f.ao, &f.b, "a").await;
    deliver(&mut f.bo, &f.a, "b").await;
    let c = rusqlite::Connection::open(&f.target_db).unwrap();
    c.execute("UPDATE ferroc_fleet_jobs_v1 SET revision=revision+1", [])
        .unwrap();
    drop(c);
    let before = f.rows();
    deliver(&mut f.ao, &f.b, "a").await;
    deliver(&mut f.bo, &f.a, "b").await;
    let result = match result(a).await.unwrap() {
        HistoryBackendOutcome::SourceObservation(v) => v,
        _ => panic!("source observation required"),
    };
    assert_eq!(
        result.unresolved(),
        Some(HistoryQueryUnresolved::Unavailable)
    );
    assert!(result.target_history().is_none());
    assert!(matches!(
        self::result(b).await.unwrap(),
        HistoryBackendOutcome::TargetReplyWritten
    ));
    assert_eq!(before, f.rows());
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn target_reply_delivery_failure_does_not_retract_source_observation() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let a = f.a.start_source(id, f.source()).unwrap();
    let b = f.b.arm_target(id, f.target()).unwrap();
    deliver(&mut f.ao, &f.b, "a").await;
    deliver(&mut f.bo, &f.a, "b").await;
    deliver(&mut f.ao, &f.b, "a").await;
    let mut item = next(&mut f.bo).await;
    let frame = item.prepare_frame().await.unwrap();
    f.a.receive(f.a.scope(), "b", &frame).unwrap();
    assert!(result(a).await.is_ok());
    drop(item);
    is_failure(result(b).await);
    assert_eq!(
        f.b.snapshot(id).unwrap().failure,
        Some(HistoryBackendFailure::WriteUnavailable)
    );
    f.stop().await;
}
struct DropFlag(Arc<AtomicBool>);
impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn aborted_join_keeps_real_blocking_input_and_output_until_dropped() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let mut rx = f.a.start_source(id, f.source()).unwrap();
    let held = next(&mut f.ao).await;
    let extra = f.source();
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = DropFlag(dropped.clone());
    let (start_tx, start_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let inner = f.a.inner.clone();
    let wait = tokio::spawn(async move {
        blocking_step(inner, id, (extra, flag), move |input| {
            start_tx.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(input)
        })
        .await
    });
    start_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    wait.abort();
    let _ = wait.await;
    f.a.request_cancel(id).unwrap();
    drop(held);
    assert!(!dropped.load(Ordering::SeqCst));
    assert!(matches!(
        rx.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    assert_eq!(f.a.snapshot(id).unwrap().blocking, 1);
    release_tx.send(()).unwrap();
    is_failure(result(rx).await);
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(f.a.snapshot(id).unwrap().blocking, 0);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn panicking_blocking_step_drops_its_capture_before_drain() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let rx = f.a.start_source(id, f.source()).unwrap();
    let held = next(&mut f.ao).await;
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = DropFlag(dropped.clone());
    let x = blocking_step(f.a.inner.clone(), id, flag, |_v| -> Result<()> {
        panic!("PUBLIC fixture blocking panic")
    })
    .await;
    assert!(x.is_err());
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(f.a.snapshot(id).unwrap().blocking, 0);
    f.a.request_cancel(id).unwrap();
    drop(held);
    is_failure(result(rx).await);
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn source_observer_drop_does_not_cancel_accepted_query_or_claim_success() {
    let mut f = Fixture::new(b"abc");
    let id = Uuid::new_v4();
    let a = f.a.start_source(id, f.source()).unwrap();
    let b = f.b.arm_target(id, f.target()).unwrap();
    drop(a);
    deliver(&mut f.ao, &f.b, "a").await;
    deliver(&mut f.bo, &f.a, "b").await;
    deliver(&mut f.ao, &f.b, "a").await;
    deliver(&mut f.bo, &f.a, "b").await;
    assert!(result(b).await.is_ok());
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if f.a.snapshot(id).unwrap().failure == Some(HistoryBackendFailure::ObserverDropped) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    f.stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn full_native_spent_history_is_not_evicted_or_reused() {
    let f = Fixture::new(b"abc");
    for _ in 0..64 {
        let id = Uuid::new_v4();
        let rx = f.b.arm_target(id, f.target()).unwrap();
        assert!(f.b.request_cancel(id).unwrap());
        is_failure(result(rx).await);
    }
    assert_eq!(f.b.inner.state.lock().unwrap().entries.len(), 64);
    assert!(
        f.b.local_scope()
            .approve_target_history(f.job.clone(), &f.target_db)
            .is_err()
    );
    f.stop().await;
}
