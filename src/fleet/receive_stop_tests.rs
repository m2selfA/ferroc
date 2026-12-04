use super::*;
#[test]
fn stop_report_cannot_regress_previously_authenticated_ack_coverage() {
    let (_t, path, r) = fixture();
    let data = b"abc";
    std::fs::write(path.with_file_name("source.bin"), data).unwrap();
    let h = r
        .open_fleet_host(&path, InventoryLimits::default())
        .unwrap();
    let (src, mut recv) = open(&h, &path, data);
    let mut window =
        crate::fleet::source_window::SourceWindow::new(r.open_fleet_source(src).unwrap(), 8)
            .unwrap();
    window
        .observe_control(recv.ready_record(8).unwrap())
        .unwrap();
    let frame = match window.next_record().unwrap() {
        crate::fleet::source_window::WindowRecord::Data { ciphertext, .. } => ciphertext.to_vec(),
        _ => panic!("expectedDATA"),
    };
    recv.write_record(&frame).unwrap();
    window.observe_control(recv.ack_record().unwrap()).unwrap();
    let mut w = window.stop(CancelReason::Operator).unwrap();
    let regressed = recv
        .test_seal_flow_control(ControlBody::Status(Status {
            phase: Phase::CancelRequested,
            bytes_received: 0,
            bytes_committed: 0,
            cleanup: Cleanup::Retained,
            receipt: None,
            error: None,
        }))
        .unwrap();
    assert!(w.observe(&regressed).is_err());
    drop(recv);
    h.close().unwrap();
}
#[test]
fn target_expired_control_can_stop_but_clock_discontinuity_cannot_mutate_row() {
    for discontinuous in [false, true] {
        let (_t, path, r) = fixture();
        let h = r
            .open_fleet_host(&path, InventoryLimits::default())
            .unwrap();
        let (src, mut receiver) = open(&h, &path, b"abc");
        let key = JobKey::from_job(receiver.snapshot().job());
        let before = serde_json::to_value(receiver.snapshot()).unwrap();
        let mut w = SourceEncoder::new(src)
            .unwrap()
            .into_stop(CancelReason::Operator)
            .unwrap();
        if discontinuous {
            receiver.records.test_discontinuous();
        } else {
            receiver.records.test_expire();
        }
        let result = receiver.stop_on_cancel(w.cancel_record());
        if discontinuous {
            assert!(result.is_err());
            assert_eq!(
                serde_json::to_value(h.get(&key).unwrap()).unwrap(),
                serde_json::to_value(Some(before)).unwrap()
            );
        } else {
            let stopped = result.unwrap();
            assert!(w.observe(stopped.status_record()).unwrap().is_some());
            assert_eq!(
                h.get(&key).unwrap().unwrap().phase(),
                Phase::CancelRequested
            );
        }
        assert_eq!(h.status().unwrap().in_flight, 0);
        assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
        h.close().unwrap();
    }
}
#[test]
fn source_expired_owner_cannot_start_new_cooperative_stop() {
    let (_t, path, _r) = fixture();
    let (src, _target) = Offer::new(&path, b"abc", 0).pair();
    let mut source = SourceEncoder::new(src).unwrap();
    source.test_expire();
    assert!(source.into_stop(CancelReason::Operator).is_err());
}

#[test]
fn stop_observer_wrong_session_does_not_accept_or_poison_valid_peer_status() {
    let (_t, path, _r) = fixture();
    let (src, mut target) = Offer::new(&path, b"abc", 0).pair();
    let (_, mut alien) = Offer::new(&path, b"abc", 0).pair();
    let mut w = SourceEncoder::new(src)
        .unwrap()
        .into_stop(CancelReason::Operator)
        .unwrap();
    let body = ControlBody::Status(Status {
        phase: Phase::CancelRequested,
        bytes_received: 0,
        bytes_committed: 0,
        cleanup: Cleanup::Retained,
        receipt: None,
        error: None,
    });
    let foreign = alien.seal_control(body.clone()).unwrap();
    assert!(w.observe(&foreign).is_err());
    let valid = target.seal_control(body).unwrap();
    assert!(w.observe(&valid).unwrap().is_some());
}
#[test]
fn sql_abort_closes_owner_without_emitting_a_stop_observation() {
    let (_t, path, r) = fixture();
    let h = r
        .open_fleet_host(&path, InventoryLimits::default())
        .unwrap();
    let (src, receiver) = open(&h, &path, b"abc");
    let key = JobKey::from_job(receiver.snapshot().job());
    let before = serde_json::to_value(receiver.snapshot()).unwrap();
    let w = SourceEncoder::new(src)
        .unwrap()
        .into_stop(CancelReason::Operator)
        .unwrap();
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("CREATE TRIGGER refuse_stop BEFORE UPDATE ON ferroc_fleet_jobs_v1 BEGIN SELECT RAISE(ABORT,'test stop SQL failure'); END;").unwrap();
    assert!(receiver.stop_on_cancel(w.cancel_record()).is_err());
    assert_eq!(h.status().unwrap().in_flight, 0);
    assert_eq!(serde_json::to_value(h.get(&key).unwrap()).unwrap(), before);
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
    h.close().unwrap();
}

use crate::fleet::{
    control::{CancelReason, Cleanup, ControlBody, Empty, Status},
    journal::Journal,
    source::SourceEncoder,
};
#[test]
fn authenticated_stop_closes_original_owner_before_frame_and_keeps_all_debt() {
    for total in [0, 3, 131073] {
        let (_t, path, r) = fixture();
        let h = r
            .open_fleet_host(&path, InventoryLimits::default())
            .unwrap();
        let data = vec![0x5a; total];
        let (src, mut receiver) = open(&h, &path, &data);
        let mut src = SourceEncoder::new(src).unwrap();
        receiver.enable_retained_checkpoints().unwrap();
        let n = total.min(65536);
        if n > 0 {
            receiver
                .write_record(&src.encode_next(&data[..n]).unwrap())
                .unwrap();
        }
        let cp = receiver.capture_retained_checkpoint().unwrap();
        let before = receiver.snapshot().clone();
        let stage = before.stage().unwrap().path().to_owned();
        let key = JobKey::from_job(before.job());
        let mut waiting = src.into_stop(CancelReason::Operator).unwrap();
        let stopped = receiver.stop_on_cancel(waiting.cancel_record()).unwrap();
        assert_eq!(h.status().unwrap().in_flight, 0);
        let row = h.get(&key).unwrap().unwrap();
        assert_eq!(row.phase(), Phase::CancelRequested);
        assert_eq!(row.received(), n as u64);
        assert_eq!(row.stage(), before.stage());
        assert_eq!(row.retained_stage().unwrap().checkpoint(), Some(&cp));
        assert!(row.receipt().is_none());
        assert_eq!(std::fs::read(&stage).unwrap(), &data[..n]);
        assert_eq!(h.inventory().unwrap().recorded_usage(), (total as u64, 1));
        let o = waiting.observe(stopped.status_record()).unwrap().unwrap();
        assert_eq!(o.bytes_received(), n as u64);
        assert_eq!(o.cleanup(), Cleanup::Retained);
        assert_eq!(o.job_digest(), before.job().digest().unwrap());
        assert!(waiting.observe(stopped.status_record()).is_err());
        h.close().unwrap();
        assert!(stage.exists());
    }
}
#[test]
fn unauthenticated_or_non_cancel_input_closes_without_false_stop_or_debt_release() {
    for wrong_kind in [false, true] {
        let (_t, path, r) = fixture();
        let h = r
            .open_fleet_host(&path, InventoryLimits::default())
            .unwrap();
        let (mut src, receiver) = open(&h, &path, b"abc");
        let before = receiver.snapshot().clone();
        let key = JobKey::from_job(before.job());
        let mut frame = src
            .seal_control(if wrong_kind {
                ControlBody::StatusRequest(Empty {})
            } else {
                ControlBody::Cancel(crate::fleet::control::Cancel {
                    reason: CancelReason::Operator,
                })
            })
            .unwrap();
        if !wrong_kind {
            *frame.last_mut().unwrap() ^= 1;
        }
        assert!(receiver.stop_on_cancel(&frame).is_err());
        assert_eq!(h.status().unwrap().in_flight, 0);
        assert_eq!(
            serde_json::to_value(h.get(&key).unwrap()).unwrap(),
            serde_json::to_value(Some(before)).unwrap()
        );
        assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
        h.close().unwrap();
    }
}
#[test]
fn stop_sql_writer_refuses_fast_and_restores_timeout_without_false_status() {
    let (_t, path, r) = fixture();
    let h = r
        .open_fleet_host(&path, InventoryLimits::default())
        .unwrap();
    let (src, receiver) = open(&h, &path, b"abc");
    let key = JobKey::from_job(receiver.snapshot().job());
    let before = serde_json::to_value(receiver.snapshot()).unwrap();
    let waiting = SourceEncoder::new(src)
        .unwrap()
        .into_stop(CancelReason::Operator)
        .unwrap();
    {
        let mut guard = h.database.lock().unwrap();
        guard
            .as_mut()
            .unwrap()
            .connection
            .busy_timeout(Duration::from_millis(1357))
            .unwrap();
    }
    let writer = rusqlite::Connection::open(&path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let start = Instant::now();
    assert!(receiver.stop_on_cancel(waiting.cancel_record()).is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(h.status().unwrap().in_flight, 0);
    {
        let mut guard = h.database.lock().unwrap();
        let db = guard.as_mut().unwrap();
        assert_eq!(
            db.connection
                .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1357
        );
        let row = Journal::existing_fenced(&mut db.connection, &db.fence)
            .unwrap()
            .get(&key)
            .unwrap()
            .unwrap();
        assert_eq!(serde_json::to_value(row).unwrap(), before);
    }
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
    h.close().unwrap();
}
#[test]
fn target_local_cancel_or_lease_revocation_cannot_mint_a_new_stop_observation() {
    for revoked in [false, true] {
        let (_t, path, r) = fixture();
        let h = r
            .open_fleet_host(&path, InventoryLimits::default())
            .unwrap();
        let (src, mut receiver) = open(&h, &path, b"abc");
        let key = JobKey::from_job(receiver.snapshot().job());
        if revoked {
            receiver.revoke();
        } else {
            h.cancel(&key, receiver.snapshot().revision()).unwrap();
        }
        let before = h.get(&key).unwrap();
        let waiting = SourceEncoder::new(src)
            .unwrap()
            .into_stop(CancelReason::Operator)
            .unwrap();
        assert!(receiver.stop_on_cancel(waiting.cancel_record()).is_err());
        assert_eq!(
            serde_json::to_value(h.get(&key).unwrap()).unwrap(),
            serde_json::to_value(before).unwrap()
        );
        assert_eq!(h.status().unwrap().in_flight, 0);
        assert_eq!(h.inventory().unwrap().recorded_usage(), (3, 1));
    }
}
#[test]
fn stop_observer_auth_failure_does_not_turn_into_success_and_retained_status_is_one_shot() {
    let (_t, path, _r) = fixture();
    let (src, mut target) = Offer::new(&path, b"abc", 0).pair();
    let mut w = SourceEncoder::new(src)
        .unwrap()
        .into_stop(CancelReason::Operator)
        .unwrap();
    let good = target
        .seal_control(ControlBody::Status(Status {
            phase: Phase::CancelRequested,
            bytes_received: 0,
            bytes_committed: 0,
            cleanup: Cleanup::Retained,
            receipt: None,
            error: None,
        }))
        .unwrap();
    let mut bad = good.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert!(w.observe(&bad).is_err());
    assert!(w.observe(&good).unwrap().is_some());
    assert!(w.observe(&good).is_err());
}
#[test]
fn stop_observer_refuses_cleanup_claim_and_unencoded_coverage() {
    for cleanup in [false, true] {
        let (_t, path, _r) = fixture();
        let (src, mut target) = Offer::new(&path, b"abc", 0).pair();
        let mut w = SourceEncoder::new(src)
            .unwrap()
            .into_stop(CancelReason::Operator)
            .unwrap();
        let frame = target
            .seal_control(ControlBody::Status(Status {
                phase: if cleanup {
                    Phase::Cancelled
                } else {
                    Phase::CancelRequested
                },
                bytes_received: if cleanup { 0 } else { 3 },
                bytes_committed: 0,
                cleanup: if cleanup {
                    Cleanup::Confirmed
                } else {
                    Cleanup::Retained
                },
                receipt: None,
                error: None,
            }))
            .unwrap();
        assert!(w.observe(&frame).is_err());
    }
}
