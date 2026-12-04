use super::*;
async fn actual_task_stop(lost_status: bool) {
    use crate::fleet::{
        inventory::InventoryLimits,
        journal::JobKey,
        relay_io::{TargetStopOutcome, run_source_with_stop, run_target_with_stop},
        source_task_journal::SourceTaskJournal,
        source_window::WindowRecord,
    };
    let t = tempfile::tempdir().unwrap();
    let root = t.path().to_path_buf();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    let data = vec![0x5a; 131073];
    std::fs::write(root.join("source/input.bin"), &data).unwrap();
    drop(new_private(&root.join("target/host.db")).unwrap());
    let original = grant(&root, &data);
    let g = original
        .grant()
        .clone()
        .validate_for_profile(original.job().clone(), LeaseProfile::SingleOwner)
        .unwrap();
    let digest = g.grant().job_digest;
    let fleet = Arc::new(FleetRelay::new());
    let (url, _relay, server_task) = server(&root, Some(fleet.clone())).await;
    let tickets = fleet
        .approve_local(&g, "source-A", "target-B", Duration::from_secs(30))
        .unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let (ready, started) = tokio::sync::oneshot::channel();
    let result = Arc::new(std::sync::Mutex::new(None));
    let observed = result.clone();
    let work_root = root.clone();
    let task_g = g.clone();
    let dropped = Arc::new(AtomicBool::new(false));
    let guard = Dropped(dropped.clone());
    let id = tasks
        .launch_cooperative(g, Duration::from_secs(25), move |cancel| {
            Box::pin(async move {
                let _guard = guard;
                let source_runtime =
                    Runtime::new(Policy::new(vec![work_root.join("source")], false)?);
                let target_runtime =
                    Runtime::new(Policy::new(vec![work_root.join("target")], false)?);
                let host = target_runtime.open_fleet_host(
                    &work_root.join("target/host.db"),
                    InventoryLimits::default(),
                )?;
                host.resume()?;
                let mut receiver =
                    host.admit_receiver(records(&task_g, Direction::TargetToSource))?;
                let stage = receiver.snapshot().stage().unwrap().path().to_owned();
                let mut window = SourceWindow::new(
                    source_runtime
                        .open_fleet_source(records(&task_g, Direction::SourceToTarget))?,
                    8,
                )?;
                let (a, b) = tokio::join!(
                    link(
                        &url,
                        tickets.source.expose_secret(),
                        &task_g,
                        Direction::SourceToTarget
                    ),
                    link(
                        &url,
                        tickets.target.expose_secret(),
                        &task_g,
                        Direction::TargetToSource
                    )
                );
                let mut a = a?;
                let mut b = b?;
                let source = async {
                    window.observe_control(&a.receive().await?)?;
                    let record = match window.next_record()? {
                        WindowRecord::Data { ciphertext, .. } => ciphertext.to_vec(),
                        _ => anyhow::bail!("source missing DATA"),
                    };
                    a.send(record).await?;
                    window.observe_control(&a.receive().await?)?;
                    let _ = ready.send(());
                    cancel.wait().await;
                    run_source_with_stop(window, a, &cancel).await
                };
                let target = async {
                    if lost_status {
                        b.send(receiver.ready_record(8)?.to_vec()).await?;
                        let frame = b.receive().await?;
                        receiver.write_record(&frame)?;
                        b.send(receiver.ack_record()?.to_vec()).await?;
                        let frame = b.receive().await?;
                        let stopped = receiver.stop_on_cancel(&frame)?;
                        let bytes_received = stopped.bytes_received();
                        drop(stopped);
                        drop(b);
                        Ok(TargetStopOutcome::StoppedLocally { bytes_received })
                    } else {
                        run_target_with_stop(receiver, b).await
                    }
                };
                let (source, target) = tokio::join!(source, target);
                let row = host.get(&JobKey::from_job(task_g.job()))?.unwrap();
                let debt = host.inventory()?.recorded_usage();
                let drained = host.status()?.in_flight;
                let bytes = std::fs::read(&stage)?;
                let destination = Path::new(&task_g.job().destination_path).exists();
                host.close()?;
                *observed.lock().unwrap() = Some((row, debt, drained, bytes, destination, target));
                source
            })
        })
        .unwrap();
    tokio::time::timeout(Duration::from_secs(8), started)
        .await
        .unwrap()
        .unwrap();
    assert!(tasks.request_cancel(id).unwrap());
    let state = terminal(&tasks, id).await;
    tasks.shutdown().await.unwrap();
    fleet.close();
    server_task.abort();
    let _ = server_task.await;
    assert!(dropped.load(Ordering::SeqCst));
    let (row, debt, drained, stage, destination, target) = result.lock().unwrap().take().unwrap();
    assert!(matches!(
        target.unwrap(),
        TargetStopOutcome::StoppedLocally {
            bytes_received: 65536
        }
    ));
    assert_eq!(row.phase(), Phase::CancelRequested);
    assert_eq!(row.received(), 65536);
    assert!(row.receipt().is_none());
    assert_eq!(debt, (131073, 1));
    assert_eq!(drained, 0);
    assert_eq!(stage, data[..65536]);
    assert!(!destination);
    assert_eq!(std::fs::read(root.join("source/input.bin")).unwrap(), data);
    assert_eq!(state.phase, TaskPhase::Interrupted);
    assert_eq!(state.failure, Some(TaskFailure::LocalStop));
    assert!(state.peer_observation.is_none());
    assert!(!state.remote_cleanup_confirmed);
    if lost_status {
        assert!(state.peer_stop_observation.is_none());
    } else {
        assert_eq!(
            state
                .peer_stop_observation
                .as_ref()
                .unwrap()
                .bytes_received(),
            65536
        );
        assert_eq!(
            state.peer_stop_observation.as_ref().unwrap().cleanup(),
            Cleanup::Retained
        );
    }
    let dbpath = root.join("source/tasks.db");
    drop(new_private(&dbpath).unwrap());
    let journal = SourceTaskJournal::open(&dbpath).unwrap();
    journal.record(&state, digest).unwrap();
    drop(journal);
    let reopened = SourceTaskJournal::open(&dbpath).unwrap();
    let history = reopened.get(id).unwrap().unwrap();
    assert_eq!(history.phase, TaskPhase::Interrupted);
    assert!(history.peer_observation.is_none());
    assert!(!history.remote_cleanup_confirmed);
    let historical = serde_json::to_value(&history).unwrap();
    assert!(historical.get("peerStopObservation").is_none());
    assert_eq!(
        history.remote_ack_delivery,
        crate::fleet::journal::RemoteAckDelivery::Unknown
    );
    println!(
        "COOPERATIVE_TASK_WS lost_status={lost_status} phase=Interrupted peer_stop={} target_phase=CancelRequested received=65536 debt=131073,1 source_history_peer_stop_absent=true",
        state.peer_stop_observation.is_some()
    );
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_task_owner_returns_peer_stop_only_after_same_relay_worker_drains() {
    actual_task_stop(false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_task_reply_loss_preserves_local_unknown_and_target_full_debt() {
    actual_task_stop(true).await;
}

use crate::fleet::{
    control::{CancelReason, Cleanup, ControlBody, Status},
    peer_stop::PeerStopObservation,
    relay_io::SourceStopOutcome,
    state::Phase,
};
fn stop_claim(g: &ValidatedGrant) -> PeerStopObservation {
    let source = SourceEncoder::new(records(g, Direction::SourceToTarget)).unwrap();
    let mut target = records(g, Direction::TargetToSource);
    let mut waiting = source.into_stop(CancelReason::Operator).unwrap();
    let record = target
        .seal_control(ControlBody::Status(Status {
            phase: Phase::CancelRequested,
            bytes_received: 0,
            bytes_committed: 0,
            cleanup: Cleanup::Retained,
            receipt: None,
            error: None,
        }))
        .unwrap();
    waiting.observe(&record).unwrap().unwrap()
}
struct Dropped(Arc<AtomicBool>);
impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
#[tokio::test]
async fn cooperative_cancel_keeps_worker_until_authenticated_retained_result() {
    let t = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(2).unwrap();
    let g = single(t.path());
    let claim = stop_claim(&g);
    let dropped = Arc::new(AtomicBool::new(false));
    let guard = Dropped(dropped.clone());
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = tokio::sync::oneshot::channel();
    let id = tasks
        .launch_cooperative(g, Duration::from_secs(3), move |cancel| async move {
            let _guard = guard;
            let _ = started.send(());
            cancel.wait().await;
            wait.await?;
            Ok(SourceStopOutcome::PeerReportedStoppedRetained(claim))
        })
        .unwrap();
    ready.await.unwrap();
    assert!(tasks.request_cancel(id).unwrap());
    assert!(!tasks.request_cancel(id).unwrap());
    tokio::task::yield_now().await;
    let pending = tasks.get(id).unwrap();
    assert_eq!(pending.phase, TaskPhase::CancelRequested);
    assert!(pending.peer_stop_observation.is_none());
    assert!(!dropped.load(Ordering::SeqCst));
    assert!(tasks.forget_finished(id).is_err());
    release.send(()).unwrap();
    let result = terminal(&tasks, id).await;
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(result.phase, TaskPhase::Interrupted);
    assert_eq!(result.failure, Some(TaskFailure::LocalStop));
    assert!(result.peer_stop_observation.is_some());
    assert!(result.peer_observation.is_none());
    assert!(result.peer_reported_committed_bytes.is_none());
    assert!(!result.remote_cleanup_confirmed);
    assert!(!tasks.request_cancel(id).unwrap());
}
#[tokio::test]
async fn cooperative_hard_shutdown_drops_worker_before_terminal_without_waiting_for_peer() {
    let t = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let dropped = Arc::new(AtomicBool::new(false));
    let guard = Dropped(dropped.clone());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = tasks
        .launch_cooperative(
            single(t.path()),
            Duration::from_secs(30),
            move |cancel| async move {
                let _guard = guard;
                let _ = tx.send(());
                cancel.wait().await;
                std::future::pending::<Result<SourceStopOutcome>>().await
            },
        )
        .unwrap();
    rx.await.unwrap();
    tasks.request_cancel(id).unwrap();
    tokio::time::timeout(Duration::from_secs(1), tasks.shutdown())
        .await
        .unwrap()
        .unwrap();
    let result = tasks.get(id).unwrap();
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(result.phase, TaskPhase::Interrupted);
    assert!(result.peer_stop_observation.is_none());
    assert!(!result.remote_cleanup_confirmed);
}
#[tokio::test]
async fn original_task_budget_caps_cooperative_cancel_wait() {
    let t = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = tasks
        .launch_cooperative(
            single(t.path()),
            Duration::from_millis(100),
            move |cancel| async move {
                let _ = tx.send(());
                cancel.wait().await;
                std::future::pending::<Result<SourceStopOutcome>>().await
            },
        )
        .unwrap();
    rx.await.unwrap();
    tasks.request_cancel(id).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(1), tasks.wait(id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.failure, Some(TaskFailure::TaskDeadline));
    assert!(result.peer_stop_observation.is_none());
    assert!(!result.remote_cleanup_confirmed);
}
#[tokio::test]
async fn cooperative_queued_cancel_releases_capture_without_invoking_worker() {
    let t = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    let dropped = Arc::new(AtomicBool::new(false));
    let guard = Dropped(dropped.clone());
    let id = tasks
        .launch_cooperative(single(t.path()), Duration::from_secs(3), move |_| {
            flag.store(true, Ordering::SeqCst);
            async move {
                let _guard = guard;
                std::future::pending::<Result<SourceStopOutcome>>().await
            }
        })
        .unwrap();
    tasks.request_cancel(id).unwrap();
    let result = terminal(&tasks, id).await;
    assert!(!ran.load(Ordering::SeqCst));
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(result.phase, TaskPhase::Interrupted);
    assert!(result.peer_stop_observation.is_none());
}
#[tokio::test]
async fn wrong_job_or_unrequested_peer_stop_cannot_become_task_observation() {
    for wrong_job in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let tasks = TransferTasks::new(1).unwrap();
        let g = single(t.path());
        let other = single(t.path());
        let claim = stop_claim(if wrong_job { &other } else { &g });
        let (tx, rx) = tokio::sync::oneshot::channel();
        let id = tasks
            .launch_cooperative(g, Duration::from_secs(3), move |cancel| async move {
                let _ = tx.send(());
                if wrong_job {
                    cancel.wait().await;
                }
                Ok(SourceStopOutcome::PeerReportedStoppedRetained(claim))
            })
            .unwrap();
        rx.await.unwrap();
        if wrong_job {
            tasks.request_cancel(id).unwrap();
        }
        let result = terminal(&tasks, id).await;
        assert_eq!(result.phase, TaskPhase::Failed);
        assert_eq!(result.failure, Some(TaskFailure::ReceiptMismatch));
        assert!(result.peer_stop_observation.is_none());
    }
}
#[tokio::test]
async fn completed_receipt_wins_after_soft_cancel_without_cleanup_claim() {
    let t = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let g = single(t.path());
    let receipt = peer_claim(&g);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = tasks
        .launch_cooperative(g, Duration::from_secs(3), move |cancel| async move {
            let _ = tx.send(());
            cancel.wait().await;
            Ok(SourceStopOutcome::Completed(receipt))
        })
        .unwrap();
    rx.await.unwrap();
    tasks.request_cancel(id).unwrap();
    let result = terminal(&tasks, id).await;
    assert_eq!(result.phase, TaskPhase::PeerReportedCompleted);
    assert!(result.peer_observation.is_some());
    assert!(result.peer_stop_observation.is_none());
    assert_eq!(result.failure, None);
    assert!(!result.remote_cleanup_confirmed);
}
#[tokio::test]
async fn cooperative_failure_after_request_stays_local_unknown() {
    let t = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = tasks
        .launch_cooperative(
            single(t.path()),
            Duration::from_secs(3),
            move |cancel| async move {
                let _ = tx.send(());
                cancel.wait().await;
                anyhow::bail!("peer reply lost")
            },
        )
        .unwrap();
    rx.await.unwrap();
    tasks.request_cancel(id).unwrap();
    let result = terminal(&tasks, id).await;
    assert_eq!(result.phase, TaskPhase::Interrupted);
    assert_eq!(result.failure, Some(TaskFailure::LocalStop));
    assert!(result.peer_stop_observation.is_none());
}
