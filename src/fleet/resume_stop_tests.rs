use super::*;
use crate::fleet::{
    control::Cleanup,
    relay_io::{
        SourceStopOutcome, TargetStopOutcome, run_source_with_stop,
        run_target_with_stop_and_checkpoints,
    },
    source_window::WindowRecord,
    sync_exec::CancelToken,
};
async fn scenario(prefix: usize, mode: u8) {
    let data = vec![0x71; 196609];
    let mut f = stopped(&data, prefix);
    std::fs::write(&f.old.source_path, &data).unwrap();
    let proof = f.proof.take().unwrap();
    let h = recovered(&f, proof);
    let old = h.get(&f.key).unwrap().unwrap();
    let (source, target) = owner_pair(&f, &f.cp);
    let grant = target.grant().clone();
    let key = JobKey::from_job(grant.job());
    h.resume_retained_recovery().unwrap();
    let mut recv = h
        .admit_retained_receiver(&f.key, old.revision(), target, data.len() as u64)
        .unwrap();
    let origin = h.get(&f.key).unwrap().unwrap();
    let admitted = recv.snapshot().clone();
    let original_id = admitted
        .stage()
        .unwrap()
        .allocation()
        .unwrap()
        .file_id()
        .unwrap()
        .to_owned();
    let rt = crate::runtime::Runtime::new(
        crate::config::Policy::new(vec![f.path.parent().unwrap().to_path_buf()], false).unwrap(),
    );
    let mut w = SourceWindow::resuming(
        rt.open_fleet_resume_source(source, data.len() as u64)
            .unwrap(),
        8,
    )
    .unwrap();
    let (mut sl, mut tl, _relay) = links(f._temp.path(), &grant).await;
    let cancel = CancelToken::new();
    let suffix = if mode == 0 { 0 } else { 65536 };
    let source = async {
        if mode != 0 && mode != 3 {
            w.observe_control(&sl.receive().await?)?;
            let frame = match w.next_record()? {
                WindowRecord::Data { ciphertext, .. } => ciphertext.to_vec(),
                _ => anyhow::bail!("missing resumed DATA"),
            };
            sl.send(frame).await?;
            w.observe_control(&sl.receive().await?)?;
            assert_eq!(w.bytes_encoded(), 65536);
            assert_eq!(w.bytes_peer_reported_contiguous(), prefix as u64 + 65536);
        }
        if mode != 3 {
            cancel.cancel();
        }
        Box::pin(run_source_with_stop(w, sl, &cancel)).await
    };
    let target = async {
        if mode == 2 {
            recv.enable_checkpoint_interval(65536)?;
            tl.send(recv.resume_ready_record(8)?.to_vec()).await?;
            let data = tl.receive().await?;
            recv.write_record(&data)?;
            tl.send(recv.resume_ack_record()?.to_vec()).await?;
            let c = tl.receive().await?;
            let stopped = recv.stop_on_cancel(&c)?;
            let bytes = stopped.bytes_received();
            drop(stopped);
            drop(tl);
            Ok(TargetStopOutcome::StoppedLocally {
                bytes_received: bytes,
            })
        } else {
            Box::pin(run_target_with_stop_and_checkpoints(recv, tl, 65536)).await
        }
    };
    let (s, t) = tokio::time::timeout(Duration::from_secs(45), async {
        tokio::join!(Box::pin(source), Box::pin(target))
    })
    .await
    .unwrap();
    let row = h.get(&key).unwrap().unwrap();
    assert_eq!(h.status().unwrap().in_flight, 0);
    assert_eq!(schema(&f.path), 13);
    assert_eq!(
        serde_json::to_value(h.get(&f.key).unwrap().unwrap()).unwrap(),
        serde_json::to_value(&origin).unwrap()
    );
    assert_eq!(std::fs::read(&f.old.source_path).unwrap(), data);
    if mode == 3 {
        let receipt = match t.unwrap() {
            TargetStopOutcome::Completed(r) => r,
            _ => panic!("unexpectedstop"),
        };
        let observed = match s.unwrap() {
            SourceStopOutcome::Completed(o) => o,
            _ => panic!("unexpectedstop"),
        };
        assert_eq!(observed.receipt(), &receipt);
        assert_eq!(row.receipt(), Some(&receipt));
        assert_eq!(std::fs::read(&f.old.destination_path).unwrap(), data);
        assert_eq!(h.inventory().unwrap().recorded_usage(), (0, 0));
    } else {
        assert!(
            matches!(t.unwrap(),TargetStopOutcome::StoppedLocally{bytes_received} if bytes_received==prefix as u64+suffix)
        );
        assert_eq!(row.phase(), Phase::CancelRequested);
        assert_eq!(row.received(), prefix as u64 + suffix);
        assert!(row.receipt().is_none());
        assert_eq!(
            h.inventory().unwrap().recorded_usage(),
            (data.len() as u64, 1)
        );
        assert!(!Path::new(&f.old.destination_path).exists());
        let state = row.retained_stage().unwrap();
        assert_eq!(
            serde_json::to_value(state).unwrap()["migration"],
            serde_json::to_value(admitted.retained_stage().unwrap()).unwrap()["migration"]
        );
        assert_eq!(
            row.stage().unwrap().allocation().unwrap().file_id(),
            Some(original_id.as_str())
        );
        let cp = state.checkpoint().unwrap();
        assert_eq!(cp.bytes(), prefix as u64 + suffix);
        let bytes = std::fs::read(&f.stage).unwrap();
        assert_eq!(
            &bytes[..(prefix as u64 + suffix) as usize],
            &data[..(prefix as u64 + suffix) as usize]
        );
        assert!(!row.is_received_disposal_candidate());
        if mode == 2 {
            assert!(s.is_err());
        } else {
            let o = match s.unwrap() {
                SourceStopOutcome::PeerReportedStoppedRetained(o) => o,
                _ => panic!("falsecompletion"),
            };
            assert_eq!(o.bytes_received(), row.received());
            assert_eq!(o.cleanup(), Cleanup::Retained);
        }
        // Even with a new fenced owner, persisted checkpoint cannot revive a
        // cancelled migration successor. Full row/debt remains unchanged.
        let stopped_owner = row.owner();
        let rev = row.revision();
        let before = serde_json::to_value(&row).unwrap();
        h.close().unwrap();
        drop(h);
        let fence = crate::fleet::fence::OwnerFence::acquire(&f.path).unwrap();
        let mut db = fence.open_connection().unwrap();
        assert!(
            db.journal()
                .unwrap()
                .recover_retained_job(&key, stopped_owner, rev)
                .is_err()
        );
        assert_eq!(
            serde_json::to_value(db.journal().unwrap().get(&key).unwrap().unwrap()).unwrap(),
            before
        );
        println!(
            "RESUME_STOP_WS prefix={prefix} suffix={suffix} mode={mode} phase=CancelRequested checkpoint={} debt={},1 migrationRetained=true noResurrection=true",
            cp.bytes(),
            data.len()
        );
        return;
    }
    h.close().unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resumed_stop_before_suffix_keeps_zero_and_nonzero_prefix() {
    for prefix in [0, 65536] {
        Box::pin(scenario(prefix, 0)).await;
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resumed_stop_after_suffix_retains_new_checkpoint_and_migration() {
    Box::pin(scenario(65536, 1)).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_resumed_stop_status_leaves_source_unknown_and_target_retained() {
    Box::pin(scenario(65536, 2)).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_capable_resumed_checkpoint_pump_still_settles_without_cancel() {
    Box::pin(scenario(65536, 3)).await;
}
