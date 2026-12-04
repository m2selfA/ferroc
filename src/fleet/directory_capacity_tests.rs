use super::*;
use crate::fleet::{
    manifest::{Comparison, EntryKind, Manifest, ManifestEntry, ManifestLimits, diff},
    sync_grant::{GrantTemplate, issue_for_plan},
    sync_plan::{MAX_PLAN_BYTES, SyncPlan, SyncTemplate, plan_add_only},
};
fn plan(root: &Path, count: usize, size: u64, seed: u8) -> SyncPlan {
    let source = Manifest::new(
        (0..count)
            .map(|i| ManifestEntry {
                path: format!("{i:04}.bin"),
                kind: EntryKind::File {
                    size,
                    mtime_ns: 1,
                    sha256: Some(Sha256::digest(b"abc").into()),
                },
            })
            .collect(),
        ManifestLimits::default(),
    )
    .unwrap();
    let target = Manifest::new(vec![], ManifestLimits::default()).unwrap();
    let s = root.join("s");
    let t = root.join("t");
    plan_add_only(
        &source,
        &diff(&source, &target, Comparison::Checksum).unwrap(),
        &SyncTemplate {
            fleet_id: Uuid::from_bytes([1; 16]),
            source_device: device_digest("source-A").unwrap(),
            target_device: device_digest("target-B").unwrap(),
            transfer_id: Uuid::from_bytes([seed; 16]),
            source_root: s.to_str().unwrap(),
            target_root: t.to_str().unwrap(),
            deadline_ms: 60000,
            idempotency_prefix: &format!("parent{seed}"),
            chunk_bytes: 65536,
        },
    )
    .unwrap()
}
fn grants(p: &SyncPlan) -> Vec<ValidatedGrant> {
    issue_for_plan(
        p,
        &GrantTemplate {
            source_session: Uuid::from_bytes([3; 16]),
            target_session: Uuid::from_bytes([4; 16]),
            authorization_seed: 11,
            epoch_seed: 22,
            issued_at_ms: 100,
            lease_ms: 30000,
            chunk_bytes: 65536,
        },
    )
    .unwrap()
    .grants()
    .iter()
    .map(|g| {
        g.grant()
            .clone()
            .validate_for_profile(g.job().clone(), LeaseProfile::SingleOwner)
            .unwrap()
    })
    .collect()
}
fn key(n: u8) -> String {
    format!("plan-{:x}", Sha256::digest([n]))
}
#[tokio::test]
async fn directory_nine_members_keep_all_original_tasks_and_ordinary_capacity() {
    let root = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let ordinary = single(root.path());
    let o = tasks
        .launch(ordinary, Duration::from_secs(5), |_| std::future::pending())
        .unwrap();
    let plan = plan(root.path(), 9, 3, 9);
    let gs = grants(&plan);
    let scope = tasks.open_directory(&key(1), &plan).unwrap();
    let mut ids = vec![];
    for g in gs {
        let observation = peer_claim(&g);
        let id = tasks
            .launch_scoped(
                g,
                Duration::from_secs(2),
                false,
                Some(&scope),
                |_| async move {
                    Ok(crate::fleet::relay_io::SourceStopOutcome::Completed(
                        observation,
                    ))
                },
            )
            .unwrap();
        let s = terminal(&tasks, id).await;
        assert_eq!(s.phase, TaskPhase::PeerReportedCompleted);
        ids.push(id);
    }
    assert_eq!(tasks.snapshots().unwrap().len(), 10);
    for id in ids {
        assert_eq!(
            tasks.get(id).unwrap().phase,
            TaskPhase::PeerReportedCompleted
        );
        assert!(tasks.forget_finished(id).is_err());
    }
    assert!(
        tasks
            .launch(single(root.path()), Duration::from_secs(1), |_| {
                std::future::pending()
            })
            .is_err()
    );
    tasks.request_cancel(o).unwrap();
    terminal(&tasks, o).await;
    tasks.forget_finished(o).unwrap();
    assert_eq!(tasks.snapshots().unwrap().len(), 9);
}
#[tokio::test]
async fn directory_scope_order_table_replay_and_default_bypass_refuse() {
    let root = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let other = TransferTasks::new(1).unwrap();
    let p = plan(root.path(), 2, 3, 10);
    let gs = grants(&p);
    let scope = tasks.open_directory(&key(2), &p).unwrap();
    assert!(
        tasks
            .check_directory_task(&scope, &gs[1], Duration::from_secs(1))
            .is_err()
    );
    assert!(
        other
            .check_directory_task(&scope, &gs[0], Duration::from_secs(1))
            .is_err()
    );
    assert!(tasks.check_batch(&gs[..1], Duration::from_secs(1)).is_err());
    assert!(
        tasks
            .launch(gs[0].clone(), Duration::from_secs(1), |_| {
                std::future::pending()
            })
            .is_err()
    );
    assert!(tasks.open_directory(&key(3), &p).is_err());
    let observed = peer_claim(&gs[0]);
    let id = tasks
        .launch_scoped(
            gs[0].clone(),
            Duration::from_secs(1),
            false,
            Some(&scope),
            |_| async move {
                Ok(crate::fleet::relay_io::SourceStopOutcome::Completed(
                    observed,
                ))
            },
        )
        .unwrap();
    terminal(&tasks, id).await;
    assert!(
        tasks
            .check_directory_task(&scope, &gs[0], Duration::from_secs(1))
            .is_err()
    );
    assert!(
        tasks
            .check_directory_task(&scope, &gs[1], Duration::from_secs(1))
            .is_ok()
    );
    scope.stop();
    assert!(
        tasks
            .check_directory_task(&scope, &gs[1], Duration::from_secs(1))
            .is_err()
    );
    assert!(tasks.open_directory(&key(2), &p).is_err());
    assert_eq!(
        tasks.get(id).unwrap().phase,
        TaskPhase::PeerReportedCompleted
    );
}
#[tokio::test]
async fn directory_pending_failure_cancel_and_shutdown_never_allow_successor() {
    for mode in [0, 1, 2] {
        let root = tempfile::tempdir().unwrap();
        let tasks = TransferTasks::new(8).unwrap();
        let p = plan(root.path(), 2, 3, 12);
        let gs = grants(&p);
        let scope = tasks.open_directory(&key(4), &p).unwrap();
        let id = tasks
            .launch_scoped(
                gs[0].clone(),
                Duration::from_secs(5),
                false,
                Some(&scope),
                move |_| async move {
                    if mode == 0 {
                        anyhow::bail!("controlled failure");
                    }
                    std::future::pending().await
                },
            )
            .unwrap();
        assert!(
            tasks
                .check_directory_task(&scope, &gs[1], Duration::from_secs(1))
                .is_err()
        );
        if mode == 1 {
            tasks.request_cancel(id).unwrap();
        }
        if mode == 2 {
            tasks.shutdown().await.unwrap();
        }
        let end = terminal(&tasks, id).await;
        assert!(matches!(
            end.phase,
            TaskPhase::Failed | TaskPhase::Interrupted
        ));
        assert!(
            tasks
                .check_directory_task(&scope, &gs[1], Duration::from_secs(1))
                .is_err()
        );
        assert!(tasks.forget_finished(id).is_err());
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn directory_duplicate_launch_race_is_atomic_and_worker_drops_before_next() {
    let root = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(1).unwrap();
    let p = plan(root.path(), 2, 3, 40);
    let gs = grants(&p);
    let scope = tasks.open_directory(&key(40), &p).unwrap();
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let attempts = (0..2)
        .map(|_| {
            let tasks = tasks.clone();
            let scope = scope.clone();
            let g = gs[0].clone();
            let barrier = barrier.clone();
            tokio::spawn(async move {
                barrier.wait().await;
                tasks.launch_scoped(g, Duration::from_secs(5), false, Some(&scope), |_| {
                    std::future::pending()
                })
            })
        })
        .collect::<Vec<_>>();
    let mut accepted = vec![];
    for attempt in attempts {
        if let Ok(id) = attempt.await.unwrap() {
            accepted.push(id);
        }
    }
    assert_eq!(accepted.len(), 1);
    assert_eq!(tasks.snapshots().unwrap().len(), 1);
    tasks.request_cancel(accepted[0]).unwrap();
    terminal(&tasks, accepted[0]).await;
    assert!(
        tasks
            .check_directory_task(&scope, &gs[1], Duration::from_secs(1))
            .is_err()
    );
    let tasks = TransferTasks::new(1).unwrap();
    let scope = tasks.open_directory(&key(41), &p).unwrap();
    struct DropFlag(Arc<AtomicBool>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst)
        }
    }
    let dropped = Arc::new(AtomicBool::new(false));
    let owned = DropFlag(dropped.clone());
    let observation = peer_claim(&gs[0]);
    let id = tasks
        .launch_scoped(
            gs[0].clone(),
            Duration::from_secs(2),
            false,
            Some(&scope),
            move |_| async move {
                let _owned = owned;
                Ok(crate::fleet::relay_io::SourceStopOutcome::Completed(
                    observation,
                ))
            },
        )
        .unwrap();
    terminal(&tasks, id).await;
    assert!(dropped.load(Ordering::SeqCst));
    assert!(
        tasks
            .check_directory_task(&scope, &gs[1], Duration::from_secs(1))
            .is_ok()
    );
}

#[tokio::test]
async fn directory_parent_cumulative_file_byte_and_run_caps_are_hard() {
    let root = tempfile::tempdir().unwrap();
    let tasks = TransferTasks::new(8).unwrap();
    let p = plan(root.path(), 4096, 0, 15);
    tasks.open_directory(&key(5), &p).unwrap();
    let extra = plan(root.path(), 1, 0, 16);
    assert!(tasks.open_directory(&key(6), &extra).is_err());
    let tasks = TransferTasks::new(8).unwrap();
    let p = plan(root.path(), 512, 1024 * 1024 * 1024, 17);
    assert_eq!(p.planned_bytes(), MAX_PLAN_BYTES);
    tasks.open_directory(&key(7), &p).unwrap();
    let extra = plan(root.path(), 1, 1, 18);
    assert!(tasks.open_directory(&key(8), &extra).is_err());
    let tasks = TransferTasks::new(8).unwrap();
    for n in 0..8 {
        let empty = plan(root.path(), 0, 0, n + 21);
        tasks.open_directory(&key(n + 20), &empty).unwrap();
    }
    assert!(
        tasks
            .open_directory(&key(99), &plan(root.path(), 0, 0, 30))
            .is_err()
    );
}
