use super::*;
use crate::fleet::{
    inventory::InventoryLimits,
    journal::JobKey,
    relay_io::{SourceStopOutcome, TargetStopOutcome, run_source_with_stop, run_target_with_stop},
    source_window::WindowRecord,
    sync_exec::CancelToken,
};
async fn scenario(total: usize, prefix: bool, mode: u8) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    let data = vec![0x5a; total];
    std::fs::write(root.join("source/input.bin"), &data).unwrap();
    let dbpath = root.join("target/host.db");
    drop(new_private(&dbpath).unwrap());
    let g = grant(root, &data);
    let fleet = Arc::new(FleetRelay::new());
    let (url, _relay, server) = server(root, Some(fleet.clone())).await;
    let tickets = fleet
        .approve_local(&g, "source-A", "target-B", fixture_window().2)
        .unwrap();
    let target_runtime = Runtime::new(Policy::new(vec![root.join("target")], false).unwrap());
    let host = target_runtime
        .open_fleet_host(&dbpath, InventoryLimits::default())
        .unwrap();
    host.resume().unwrap();
    let mut recv = host
        .admit_receiver(records(&g, Direction::TargetToSource))
        .unwrap();
    let stage = recv.snapshot().stage().unwrap().path().to_owned();
    let source_runtime = Runtime::new(Policy::new(vec![root.join("source")], false).unwrap());
    let mut window = SourceWindow::new(
        source_runtime
            .open_fleet_source(records(&g, Direction::SourceToTarget))
            .unwrap(),
        8,
    )
    .unwrap();
    let (a, b) = tokio::join!(
        link(
            &url,
            tickets.source.expose_secret(),
            &g,
            Direction::SourceToTarget
        ),
        link(
            &url,
            tickets.target.expose_secret(),
            &g,
            Direction::TargetToSource
        )
    );
    let mut a = a.unwrap();
    let mut b = b.unwrap();
    let cancel = CancelToken::new();
    let expected = if prefix { total.min(65536) as u64 } else { 0 };
    let source = async {
        if prefix {
            window.observe_control(&a.receive().await?)?;
            let encoded = match window.next_record()? {
                WindowRecord::Data { ciphertext, .. } => ciphertext.to_vec(),
                _ => anyhow::bail!("missing fixture DATA"),
            };
            a.send(encoded).await?;
            window.observe_control(&a.receive().await?)?;
        }
        if mode < 3 {
            cancel.cancel();
        }
        run_source_with_stop(window, a, &cancel).await
    };
    let target = async {
        if mode == 1 {
            b.send(recv.ready_record(8)?.to_vec()).await?;
            let mut input = b.receive().await?;
            if prefix {
                recv.write_record(&input)?;
                b.send(recv.ack_record()?.to_vec()).await?;
                input = b.receive().await?;
            }
            let stopped = recv.stop_on_cancel(&input)?;
            let count = stopped.bytes_received();
            drop(stopped);
            drop(b);
            Ok(TargetStopOutcome::StoppedLocally {
                bytes_received: count,
            })
        } else if mode == 2 {
            crate::fleet::relay_io::run_target(recv, b)
                .await
                .map(TargetStopOutcome::Completed)
        } else if mode >= 4 {
            crate::fleet::relay_io::run_stop_target_after_settle(recv, b, async |_| {
                cancel.cancel();
                if mode == 5 {
                    anyhow::bail!("fixture drops final ACK after durable local settlement");
                }
                Ok(())
            })
            .await
        } else {
            run_target_with_stop(recv, b).await
        }
    };
    let (sr, tr) = tokio::join!(source, target);
    fleet.close();
    server.abort();
    let _ = server.await;
    println!("PEER_STOP_WS total={total} prefix={prefix} mode={mode} source={sr:?} target={tr:?}");
    let row = host.get(&JobKey::from_job(g.job())).unwrap().unwrap();
    assert_eq!(host.status().unwrap().in_flight, 0);
    assert_eq!(std::fs::read(root.join("source/input.bin")).unwrap(), data);
    if mode >= 3 {
        if mode >= 4 {
            assert!(cancel.is_cancelled());
        }
        if mode == 5 {
            assert!(sr.is_err());
            assert!(tr.is_err());
            assert!(row.receipt().is_some());
            assert_eq!(row.phase(), crate::fleet::state::Phase::Completed);
            assert_eq!(std::fs::read(&g.job().destination_path).unwrap(), data);
            assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
            host.close().unwrap();
            return;
        }
        let s = match sr.unwrap() {
            SourceStopOutcome::Completed(s) => s,
            _ => panic!("unexpected stop"),
        };
        let receipt = match tr.unwrap() {
            TargetStopOutcome::Completed(r) => r,
            _ => panic!("unexpected stop"),
        };
        assert_eq!(s.receipt(), &receipt);
        assert_eq!(row.receipt(), Some(&receipt));
        assert_eq!(std::fs::read(&g.job().destination_path).unwrap(), data);
        assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    } else {
        assert!(row.receipt().is_none());
        assert!(!Path::new(&g.job().destination_path).exists());
        assert_eq!(
            host.inventory().unwrap().recorded_usage(),
            (total as u64, 1)
        );
        assert_eq!(std::fs::read(&stage).unwrap(), &data[..expected as usize]);
        if mode == 0 {
            let o = match sr.unwrap() {
                SourceStopOutcome::PeerReportedStoppedRetained(o) => o,
                _ => panic!("falsecompletion"),
            };
            assert_eq!(o.bytes_received(), expected);
            assert_eq!(o.cleanup(), crate::fleet::control::Cleanup::Retained);
            assert!(
                matches!(tr.unwrap(),TargetStopOutcome::StoppedLocally{bytes_received} if bytes_received==expected)
            );
            assert_eq!(row.phase(), crate::fleet::state::Phase::CancelRequested);
        } else {
            assert!(sr.is_err());
            if mode == 1 {
                assert!(matches!(
                    tr.unwrap(),
                    TargetStopOutcome::StoppedLocally { .. }
                ));
                assert_eq!(row.phase(), crate::fleet::state::Phase::CancelRequested);
            } else {
                assert!(tr.is_err());
                assert_eq!(row.phase(), crate::fleet::state::Phase::Transferring);
            }
        }
    }
    host.close().unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn authenticated_ws_stop_before_data_retains_zero_and_nonzero_slots() {
    for size in [0, 131073] {
        scenario(size, false, 0).await;
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn authenticated_ws_stop_after_data_retains_partial_stage_and_debt() {
    scenario(131073, true, 0).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_stop_status_keeps_source_unknown_and_target_local_stop() {
    scenario(131073, true, 1).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ordinary_target_pump_does_not_opt_in_to_stop() {
    scenario(131073, false, 2).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_stop_capable_pumps_still_complete_when_not_cancelled() {
    scenario(131073, false, 3).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancellation_after_target_settlement_keeps_authenticated_final_receipt() {
    scenario(131073, false, 4).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_after_settle_with_lost_final_ack_keeps_target_history_and_source_unknown() {
    scenario(131073, false, 5).await;
}
