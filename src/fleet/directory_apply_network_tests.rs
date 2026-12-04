use super::*;
use crate::fleet::{
    directory_apply::{
        DirectoryRun,
        tests::{local, review},
    },
    inventory::InventoryLimits,
    sync_exec::{CancelToken, PreparedFile},
    sync_grant::{GrantTemplate, issue_for_plan},
    sync_plan::SyncTemplate,
    sync_run::RunState,
};
fn template<'a>(source: &'a str, target: &'a str, prefix: &'a str) -> SyncTemplate<'a> {
    SyncTemplate {
        fleet_id: Uuid::from_bytes([1; 16]),
        source_device: device_digest("source-A").unwrap(),
        target_device: device_digest("target-B").unwrap(),
        transfer_id: Uuid::new_v4(),
        source_root: source,
        target_root: target,
        deadline_ms: 60000,
        idempotency_prefix: prefix,
        chunk_bytes: 65536,
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_directory_add_replace_zero_and_nine_files_across_batches() {
    run_fixture(false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_directory_later_source_drift_preserves_prior_receipt_and_stops() {
    run_fixture(true).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_directory_refuses_wrong_source_target_runtime_and_job_with_full_debt() {
    for wrong in ["source-runtime", "target-runtime", "job"] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let source = root.join("source");
        let target = root.join("target");
        let state = root.join("state");
        let state2 = root.join("state2");
        for p in [&source, &target, &state, &state2] {
            make_directory(p).unwrap();
        }
        for p in [state.join("host.db"), state2.join("host.db")] {
            drop(new_private(&p).unwrap());
        }
        std::fs::write(source.join("a.bin"), b"abc").unwrap();
        std::fs::write(source.join("b.bin"), b"def").unwrap();
        let sr = Runtime::new(Policy::new(vec![source.clone()], false).unwrap());
        let sr2 = Runtime::new(Policy::new(vec![source.clone()], false).unwrap());
        let tr = Runtime::new(Policy::new(vec![target.clone(), state.clone()], false).unwrap());
        let tr2 = Runtime::new(Policy::new(vec![target.clone(), state2.clone()], false).unwrap());
        let host = tr
            .open_fleet_host(&state.join("host.db"), InventoryLimits::default())
            .unwrap();
        let host2 = tr2
            .open_fleet_host(&state2.join("host.db"), InventoryLimits::default())
            .unwrap();
        host.resume().unwrap();
        host2.resume().unwrap();
        let p = review(&sr, &tr, &source, &target, false);
        let token = CancelToken::new();
        let a = sr
            .approve_fleet_directory_apply(
                &p,
                Direction::SourceToTarget,
                local("source-A", false),
                &token,
            )
            .unwrap();
        let b = tr
            .approve_fleet_directory_apply(
                &p,
                Direction::TargetToSource,
                local("target-B", false),
                &token,
            )
            .unwrap();
        let mut run = DirectoryRun::new(
            &p,
            a,
            b,
            &template(
                source.to_str().unwrap(),
                target.to_str().unwrap(),
                "wrong-owner",
            ),
            8,
        )
        .unwrap();
        let g = crate::fleet::issuance::propose(
            run.plan().files()[usize::from(wrong == "job")]
                .job()
                .clone(),
            crate::fleet::issuance::ProposalOptions {
                source_session: Uuid::new_v4(),
                target_session: Uuid::new_v4(),
                profile: crate::fleet::job::LeaseProfile::SingleOwner,
                issued_at_ms: 100,
                lease_ms: 30000,
                chunk_bytes: 65536,
            },
        )
        .unwrap();
        let registry = Arc::new(FleetRelay::new());
        let (url, _, server) = server(root, Some(registry.clone())).await;
        let used_source = if wrong == "source-runtime" { &sr2 } else { &sr };
        let used_host = if wrong == "target-runtime" {
            &host2
        } else {
            &host
        };
        let status = run
            .run_next_batch(&token, |_, _| {
                let g = g.clone();
                let registry = &registry;
                let url = &url;
                async move {
                    let ticket = registry.approve_local(
                        &g,
                        "source-A",
                        "target-B",
                        Duration::from_secs(30),
                    )?;
                    let source = link(
                        url,
                        ticket.source.expose_secret(),
                        &g,
                        Direction::SourceToTarget,
                    )
                    .await?;
                    let target = link(
                        url,
                        ticket.target.expose_secret(),
                        &g,
                        Direction::TargetToSource,
                    )
                    .await?;
                    Ok(PreparedFile {
                        window: SourceWindow::new(
                            used_source
                                .open_fleet_source(records(&g, Direction::SourceToTarget))?,
                            4,
                        )?,
                        receiver: used_host
                            .admit_receiver(records(&g, Direction::TargetToSource))?,
                        source,
                        target,
                    })
                }
            })
            .await
            .unwrap();
        assert_eq!(status.state, RunState::Blocked);
        assert_eq!(status.settled, 0);
        assert!(run.ledger().failure().unwrap().reason.contains("binding"));
        let row = used_host
            .get(&crate::fleet::journal::JobKey::from_job(g.job()))
            .unwrap()
            .unwrap();
        assert!(row.receipt().is_none());
        assert_eq!(
            std::fs::metadata(row.stage().unwrap().path())
                .unwrap()
                .len(),
            0
        );
        assert_eq!(used_host.inventory().unwrap().recorded_usage(), (3, 1));
        assert!(!target.join("a.bin").exists());
        assert!(!target.join("b.bin").exists());
        host.close().unwrap();
        host2.close().unwrap();
        registry.close();
        server.abort();
        let _ = server.await;
    }
}

#[test]
fn directory_fresh_receiver_rejects_noncontiguous_authenticated_data() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    make_directory(&root.join("source")).unwrap();
    make_directory(&root.join("target")).unwrap();
    let state = root.join("state");
    make_directory(&state).unwrap();
    drop(new_private(&state.join("host.db")).unwrap());
    let rt = Runtime::new(Policy::new(vec![root.join("target"), state.clone()], false).unwrap());
    let host = rt
        .open_fleet_host(&state.join("host.db"), InventoryLimits::default())
        .unwrap();
    host.resume().unwrap();
    let g = grant(root, b"abc");
    let mut source = records(&g, Direction::SourceToTarget);
    let mut receiver = host
        .admit_receiver(records(&g, Direction::TargetToSource))
        .unwrap();
    assert!(receiver.directory_binding(&rt, g.job()));
    receiver
        .write_record(&source.seal_data(1, b"b").unwrap())
        .unwrap();
    let bytes = std::fs::read(receiver.snapshot().stage().unwrap().path()).unwrap();
    assert_eq!(bytes[1], b'b');
    assert_eq!(receiver.snapshot().received(), 1);
    assert!(receiver.snapshot().receipt().is_none());
    assert_eq!(host.inventory().unwrap().recorded_usage(), (3, 1));
    println!("ACTUAL_AUTHENTICATED_NONCONTIGUOUS_DATA offset1 bytes1 noReceipt fullDebt3plus1");
    assert!(
        !receiver.directory_binding(&rt, g.job()),
        "directory admission must not treat zero contiguous with out-of-order DATA as fresh"
    );
    drop(receiver);
    host.close().unwrap();
}

async fn run_fixture(mutate: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = root.join("source");
    let target = root.join("target");
    let state = root.join("state");
    for p in [&source, &target, &state] {
        make_directory(p).unwrap();
    }
    for i in 0..9 {
        std::fs::write(source.join(format!("{i}.bin")), vec![i as u8; 3]).unwrap();
    }
    std::fs::write(target.join("retained.txt"), b"keep").unwrap();
    drop(new_private(&state.join("host.db")).unwrap());
    let sr = Runtime::new(Policy::new(vec![source.clone()], false).unwrap());
    let tr = Runtime::new(Policy::new(vec![target.clone(), state.clone()], false).unwrap());
    let host = tr
        .open_fleet_host(&state.join("host.db"), InventoryLimits::default())
        .unwrap();
    host.resume().unwrap();
    let registry = Arc::new(FleetRelay::new());
    let (url, _, server) = server(root, Some(registry.clone())).await;
    let token = CancelToken::new();
    let run_round = |replace: bool| {
        let p = review(&sr, &tr, &source, &target, replace);
        let a = sr
            .approve_fleet_directory_apply(
                &p,
                Direction::SourceToTarget,
                local("source-A", replace),
                &token,
            )
            .unwrap();
        let b = tr
            .approve_fleet_directory_apply(
                &p,
                Direction::TargetToSource,
                local("target-B", replace),
                &token,
            )
            .unwrap();
        (p, a, b)
    };
    let (p, a, b) = run_round(false);
    let mut run = DirectoryRun::new(
        &p,
        a,
        b,
        &template(
            source.to_str().unwrap(),
            target.to_str().unwrap(),
            "directory-initial",
        ),
        if mutate { 1 } else { 8 },
    )
    .unwrap();
    let grants = issue_for_plan(
        run.plan(),
        &GrantTemplate {
            source_session: Uuid::from_bytes([3; 16]),
            target_session: Uuid::from_bytes([4; 16]),
            authorization_seed: 71,
            epoch_seed: 81,
            issued_at_ms: 100,
            lease_ms: 30000,
            chunk_bytes: 65536,
        },
    )
    .unwrap();
    let prepare = |index: usize, _job: JobSpec| {
        let g = grants.grants()[index].clone();
        let registry = &registry;
        let url = &url;
        let sr = &sr;
        let host = &host;
        async move {
            let tickets =
                registry.approve_local(&g, "source-A", "target-B", Duration::from_secs(30))?;
            let source = link(
                url,
                tickets.source.expose_secret(),
                &g,
                Direction::SourceToTarget,
            )
            .await?;
            let target = link(
                url,
                tickets.target.expose_secret(),
                &g,
                Direction::TargetToSource,
            )
            .await?;
            let window = SourceWindow::new(
                sr.open_fleet_source(records(&g, Direction::SourceToTarget))?,
                4,
            )?;
            let receiver = host.admit_receiver(records(&g, Direction::TargetToSource))?;
            Ok(PreparedFile {
                window,
                source,
                receiver,
                target,
            })
        }
    };
    let first = run.run_next_batch(&token, prepare).await.unwrap();
    assert_eq!(first.state, RunState::Running);
    assert_eq!(first.settled, if mutate { 1 } else { 8 });
    assert_eq!(run.batches_completed(), 1);
    if mutate {
        std::fs::write(source.join("1.bin"), b"new").unwrap();
        let status = run
            .run_next_batch(&token, |_, _| async {
                panic!("stale source must refuse before preparation")
            })
            .await
            .unwrap();
        assert_eq!(status.state, RunState::Blocked);
        assert_eq!(status.settled, 1);
        assert!(run.ledger().entries()[0].receipt().is_some());
        assert!(!target.join("1.bin").exists());
        assert!(
            run.run_next_batch(&token, |_, _| async { panic!("terminal") })
                .await
                .is_err()
        );
    } else {
        let complete = run.run_next_batch(&token, prepare).await.unwrap();
        assert_eq!(complete.state, RunState::Complete);
        assert_eq!(complete.settled, 9);
        assert_eq!(run.batches_completed(), 2);
        for file in run.plan().files() {
            let row = host
                .get(&crate::fleet::journal::JobKey::from_job(file.job()))
                .unwrap()
                .unwrap();
            assert_eq!(
                row.receipt(),
                run.ledger()
                    .entries()
                    .iter()
                    .find(|e| e.path() == file.path)
                    .unwrap()
                    .receipt()
            );
            assert!(row.stage().is_none());
            assert_eq!(
                std::fs::read(target.join(&file.path)).unwrap(),
                std::fs::read(source.join(&file.path)).unwrap()
            );
        }
        drop(run);
        let (p, a, b) = run_round(false);
        let mut empty = DirectoryRun::new(
            &p,
            a,
            b,
            &template(
                source.to_str().unwrap(),
                target.to_str().unwrap(),
                "directory-empty",
            ),
            8,
        )
        .unwrap();
        let status = empty
            .run_next_batch(&token, |_, _| async {
                panic!("unchanged tree must send nothing")
            })
            .await
            .unwrap();
        assert_eq!(status.state, RunState::Complete);
        assert_eq!(status.planned, 0);
        drop(empty);
        std::fs::write(source.join("4.bin"), b"changed").unwrap();
        let (p, a, b) = run_round(true);
        let mut replace = DirectoryRun::new(
            &p,
            a,
            b,
            &template(
                source.to_str().unwrap(),
                target.to_str().unwrap(),
                "directory-changed",
            ),
            8,
        )
        .unwrap();
        assert_eq!(replace.plan().files().len(), 1);
        let g = crate::fleet::issuance::propose(
            replace.plan().files()[0].job().clone(),
            crate::fleet::issuance::ProposalOptions {
                source_session: Uuid::new_v4(),
                target_session: Uuid::new_v4(),
                profile: crate::fleet::job::LeaseProfile::SingleOwner,
                issued_at_ms: 100,
                lease_ms: 30000,
                chunk_bytes: 65536,
            },
        )
        .unwrap();
        let status = replace
            .run_next_batch(&token, |_, _| {
                let g = g.clone();
                let registry = &registry;
                let url = &url;
                let sr = &sr;
                let host = &host;
                async move {
                    let tickets = registry.approve_local(
                        &g,
                        "source-A",
                        "target-B",
                        Duration::from_secs(30),
                    )?;
                    let source = link(
                        url,
                        tickets.source.expose_secret(),
                        &g,
                        Direction::SourceToTarget,
                    )
                    .await?;
                    let target = link(
                        url,
                        tickets.target.expose_secret(),
                        &g,
                        Direction::TargetToSource,
                    )
                    .await?;
                    Ok(PreparedFile {
                        window: SourceWindow::new(
                            sr.open_fleet_source(records(&g, Direction::SourceToTarget))?,
                            4,
                        )?,
                        receiver: host.admit_receiver(records(&g, Direction::TargetToSource))?,
                        source,
                        target,
                    })
                }
            })
            .await
            .unwrap();
        assert_eq!(
            status.state,
            RunState::Complete,
            "replacement ledger: {:?}",
            replace.ledger().failure()
        );
        assert_eq!(std::fs::read(target.join("4.bin")).unwrap(), b"changed");
        assert_eq!(std::fs::read(target.join("retained.txt")).unwrap(), b"keep");
    }
    assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    host.close().unwrap();
    registry.close();
    server.abort();
    let _ = server.await;
}
