use super::*;
use crate::fleet::{
    directory_observation::{ScanBudget, ScanDescriptor, ScanReply, read_observation},
    directory_plan::{self, EndpointExpectation, PlanConstraints},
    identity::make_directory,
    issuance::{ProposalOptions, propose},
    job::LeaseProfile,
    local_rounds::{LocalRoundActivation, tests::F},
    manifest_view::{ManifestPages, PageLimits},
};
use serde_json::json;
fn epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}
fn setup(f: &F) -> (Arc<ReviewPlan>, PathBuf, PathBuf) {
    setup_count(f, 2)
}
fn setup_count(f: &F, count: usize) -> (Arc<ReviewPlan>, PathBuf, PathBuf) {
    let (p, s, t, _, _) = setup_material(f, count);
    (p, s, t)
}
fn setup_material(f: &F, count: usize) -> (Arc<ReviewPlan>, PathBuf, PathBuf, Vec<u8>, Vec<u8>) {
    let s = f.root.path().join("work/src-data");
    let t = f.root.path().join("work/dst-data");
    make_directory(&s).unwrap();
    make_directory(&t).unwrap();
    std::fs::write(s.join("a.bin"), b"abc").unwrap();
    std::fs::write(s.join("b.bin"), vec![7; 131073]).unwrap();
    for i in 2..count {
        std::fs::write(s.join(format!("c{i:02}.bin")), b"abc").unwrap();
    }
    let obs = |runtime: &Runtime, root: &Path, dev: &str| {
        let o = runtime
            .scan_fleet_manifest(
                root,
                crate::fleet::manifest_scan::ScanLimits::default(),
                &CancelToken::new(),
            )
            .unwrap();
        let d = ScanDescriptor {
            device_id: dev.into(),
            alias: "data".into(),
            root: root.to_str().unwrap().into(),
            exclusions: vec![],
            limits: ScanBudget::default(),
            files_hashed: o.files_hashed(),
            bytes_hashed: o.bytes_hashed(),
        };
        let pages = ManifestPages::observed(
            o,
            PageLimits {
                max_json_bytes: 128 * 1024,
                ..PageLimits::default()
            },
        )
        .unwrap();
        let p = pages.page(None).unwrap();
        assert!(p.next_cursor.is_none());
        let mut b = serde_json::to_vec(&ScanReply::new(d, p)).unwrap();
        b.push(b'\n');
        b
    };
    let source_raw = obs(&f.source, &s, "dev-a");
    let target_raw = obs(&f.target, &t, "dev-b");
    let p = directory_plan::build(
        read_observation(std::io::Cursor::new(&source_raw)).unwrap(),
        read_observation(std::io::Cursor::new(&target_raw)).unwrap(),
        PlanConstraints {
            version: 1,
            source: EndpointExpectation {
                device_id: "dev-a".into(),
                alias: "data".into(),
                root: s.to_str().unwrap().into(),
            },
            target: EndpointExpectation {
                device_id: "dev-b".into(),
                alias: "data".into(),
                root: t.to_str().unwrap().into(),
            },
            quick: false,
            allow_replace: false,
            max_selected_files: count,
            max_selected_bytes: 200000,
        },
    )
    .unwrap();
    (Arc::new(p), s, t, source_raw, target_raw)
}
fn endpoints(
    f: &F,
    review: Arc<ReviewPlan>,
    s: &Path,
    t: &Path,
) -> (DirectoryEndpoint, DirectoryEndpoint) {
    let template = SyncTemplate {
        fleet_id: f.base.job().fleet_id,
        source_device: crate::fleet::protocol::device_digest("dev-a").unwrap(),
        target_device: crate::fleet::protocol::device_digest("dev-b").unwrap(),
        transfer_id: Uuid::new_v4(),
        source_root: s.to_str().unwrap(),
        target_root: t.to_str().unwrap(),
        deadline_ms: epoch() + 300000,
        idempotency_prefix: "directory-endpoint",
        chunk_bytes: 65536,
    };
    let approved = |rt: &Arc<Runtime>, role, dev: &str| {
        rt.approve_fleet_directory_apply(
            &review,
            role,
            ApplyApproval {
                local_device_id: dev.into(),
                allow_replace: false,
                max_files: review.constraints.max_selected_files,
                max_bytes: 200000,
            },
            &CancelToken::new(),
        )
        .unwrap()
        .into_endpoint(rt, review.clone(), &template)
        .unwrap()
    };
    (
        approved(&f.source, Direction::SourceToTarget, "dev-a"),
        approved(&f.target, Direction::TargetToSource, "dev-b"),
    )
}
fn grant(file: &PlannedFile) -> ValidatedGrant {
    propose(
        file.job().clone(),
        ProposalOptions {
            source_session: Uuid::new_v4(),
            target_session: Uuid::new_v4(),
            profile: LeaseProfile::SingleOwner,
            issued_at_ms: epoch() - 1000,
            lease_ms: 120000,
            chunk_bytes: 65536,
        },
    )
    .unwrap()
}
fn clock() -> ApprovedLocalClock {
    ApprovedLocalClock::single_owner_system_clock(1).unwrap()
}
#[tokio::test]
async fn endpoint_refuses_out_of_order_file_and_wrong_runtime_or_plan() {
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (mut a, _) = endpoints(&f, p, &s, &t);
    let (_b, _out, _session, _rx) = f.bind(true);
    let g = grant(&a.plan().files()[1]);
    assert!(a.admit_next(Uuid::new_v4(), g, clock()).is_err());
    assert!(a.is_closed());
    assert_eq!(a.next_index(), 0);
}
#[tokio::test]
async fn endpoint_activation_rechecks_mutated_source_and_closes_selected_owner() {
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (mut a, _) = endpoints(&f, p, &s, &t);
    let (backend, _out, _session, mut rx) = f.bind(true);
    let id = Uuid::new_v4();
    let admission = a
        .admit_next(id, grant(&a.plan().files()[0]), clock())
        .unwrap();
    let command = rx.recv().await.unwrap();
    let binding = command.round.directory.clone().unwrap();
    std::fs::write(s.join("a.bin"), b"xyz").unwrap();
    let err = command.approval(&f.source).err().unwrap();
    assert!(err.to_string().contains("content changed"));
    assert!(!command.finish(&f.source, Err(err)));
    assert!(admission.wait().await.is_err());
    assert!(binding.life.lock().unwrap().source_guard.is_none());
    backend.shutdown().await.unwrap();
}
#[tokio::test]
async fn endpoint_mcp_registration_rechecks_after_activation_and_shutdown_releases_source() {
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (mut a, _) = endpoints(&f, p, &s, &t);
    let (backend, _out, _session, mut rx) = f.bind(true);
    let id = Uuid::new_v4();
    let admission = a
        .admit_next(id, grant(&a.plan().files()[0]), clock())
        .unwrap();
    let command = rx.recv().await.unwrap();
    let binding = command.round.directory.clone().unwrap();
    assert!(command.approval(&f.source).is_ok());
    assert!(command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)));
    admission.wait().await.unwrap();
    std::fs::write(s.join("a.bin"), b"xyz").unwrap();
    let m = f.source.fleet_mcp().unwrap().unwrap();
    let before = m.task_table().snapshots().unwrap().len();
    assert!(m.send_file(id, std::time::Duration::from_secs(30)).is_err());
    assert_eq!(m.task_table().snapshots().unwrap().len(), before);
    backend.shutdown().await.unwrap();
    f.source.shutdown().await;
    assert!(binding.life.lock().unwrap().source_guard.is_none());
}
#[tokio::test]
async fn stale_round_never_revives_after_source_bytes_are_restored() {
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (mut a, _) = endpoints(&f, p, &s, &t);
    let (backend, _out, _session, mut rx) = f.bind(true);
    let id = Uuid::new_v4();
    let admission = a
        .admit_next(id, grant(&a.plan().files()[0]), clock())
        .unwrap();
    let command = rx.recv().await.unwrap();
    let binding = command.round.directory.clone().unwrap();
    let proposal = command.round.proposal.clone();
    assert!(command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)));
    admission.wait().await.unwrap();
    std::fs::write(s.join("a.bin"), b"xyz").unwrap();
    let first = binding.check(&f.source, &proposal, RoleFile::Source);
    assert!(first.is_err());
    std::fs::write(s.join("a.bin"), b"abc").unwrap();
    let revived = binding
        .check(&f.source, &proposal, RoleFile::Source)
        .is_ok();
    let retained = binding.life.lock().unwrap().source_guard.is_some();
    backend.shutdown().await.unwrap();
    f.source.shutdown().await;
    assert!(
        !revived,
        "restoring bytes must not revive a faulted directory approval"
    );
    assert!(
        !retained,
        "stale directory fault must release the retained source file immediately"
    );
}

#[tokio::test]
async fn selected_source_guard_is_released_when_activation_command_is_dropped() {
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (mut a, _) = endpoints(&f, p, &s, &t);
    let (backend, _out, _session, mut rx) = f.bind(true);
    let id = Uuid::new_v4();
    let pending = a
        .admit_next(id, grant(&a.plan().files()[0]), clock())
        .unwrap();
    let command = rx.recv().await.unwrap();
    let binding = command.round.directory.clone().unwrap();
    assert!(binding.life.lock().unwrap().source_guard.is_some());
    drop(command);
    assert!(pending.wait().await.is_err());
    assert!(binding.life.lock().unwrap().source_guard.is_none());
    backend.shutdown().await.unwrap();
}
#[tokio::test]
async fn source_coordinator_cancel_and_drop_before_activation_never_start_task() {
    use crate::fleet::sync_run::RunState;
    use std::time::Duration;
    for drop_future in [false, true] {
        let f = F::new();
        let (p, s, t) = setup(&f);
        let (a, _) = endpoints(&f, p, &s, &t);
        let (backend, _out, _session, mut commands) = f.bind(true);
        let mut run = DirectorySourceRun::new(a).unwrap();
        let id = Uuid::new_v4();
        let proposal = grant(&run.plan().files()[0]);
        let token = CancelToken::new();
        let binding;
        {
            let mut future =
                Box::pin(run.run_next(id, proposal, clock(), Duration::from_secs(30), &token));
            let command = tokio::select! {biased;value=commands.recv()=>value.unwrap(),value=&mut future=>panic!("completed before activation: {:?}",value)};
            binding = command.round.directory.clone().unwrap();
            if drop_future {
                drop(future);
            } else {
                token.cancel();
                assert_eq!(future.await.unwrap().state, RunState::Cancelled);
            }
            drop(command);
        }
        assert!(binding.life.lock().unwrap().source_guard.is_none());
        assert!(
            f.source
                .fleet_mcp()
                .unwrap()
                .unwrap()
                .task_table()
                .snapshots()
                .unwrap()
                .is_empty()
        );
        let g = grant(&run.plan().files()[0]);
        assert!(
            run.run_next(
                Uuid::new_v4(),
                g,
                clock(),
                Duration::from_secs(1),
                &CancelToken::new()
            )
            .await
            .is_err()
        );
        backend.shutdown().await.unwrap();
        f.source.shutdown().await;
    }
}
#[tokio::test]
async fn closed_round_history_releases_directory_handles_after_endpoint_drop() {
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (mut a, _) = endpoints(&f, p, &s, &t);
    let weak = Arc::downgrade(&a.root);
    let (backend, _out, _session, mut rx) = f.bind(true);
    let id = Uuid::new_v4();
    let admission = a
        .admit_next(id, grant(&a.plan().files()[0]), clock())
        .unwrap();
    let command = rx.recv().await.unwrap();
    let binding = command.round.directory.clone().unwrap();
    drop(command);
    assert!(admission.wait().await.is_err());
    assert!(binding.life.lock().unwrap().source_guard.is_none());
    drop(a);
    let old_roots_retained = weak.upgrade().is_some();
    let renamed = std::fs::rename(&s, s.with_extension("moved")).is_ok();
    backend.shutdown().await.unwrap();
    f.source.shutdown().await;
    assert!(
        !old_roots_retained,
        "spent round history must not retain live directory handles after endpoint is dropped"
    );
    assert!(
        renamed,
        "completed/rejected endpoint must release Windows root handles"
    );
}

#[tokio::test]
async fn source_task_terminal_without_setup_handoff_releases_directory_file() {
    use std::time::Duration;
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (mut a, _) = endpoints(&f, p, &s, &t);
    let (backend, _out, _scope, mut rx) = f.bind(true);
    let id = Uuid::new_v4();
    let admission = a
        .admit_next(id, grant(&a.plan().files()[0]), clock())
        .unwrap();
    let command = rx.recv().await.unwrap();
    let binding = command.round.directory.clone().unwrap();
    assert!(command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)));
    admission.wait().await.unwrap();
    let service = f.source.fleet_mcp().unwrap().unwrap();
    let task = service.send_file(id, Duration::from_millis(25)).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(2), service.wait_current_outcome(task))
            .await
            .unwrap()
            .is_err()
    );
    let retained = binding.life.lock().unwrap().source_guard.is_some();
    backend.shutdown().await.unwrap();
    f.source.shutdown().await;
    assert!(
        !retained,
        "terminal MCP task before lease handoff must release its selected directory file"
    );
}

#[tokio::test]
async fn source_task_cancel_or_shutdown_before_lease_releases_guard() {
    use std::time::Duration;
    for shutdown in [false, true] {
        let f = F::new();
        let (p, s, t) = setup(&f);
        let (mut a, _) = endpoints(&f, p, &s, &t);
        let (backend, _out, _scope, mut rx) = f.bind(true);
        let id = Uuid::new_v4();
        let admission = a
            .admit_next(id, grant(&a.plan().files()[0]), clock())
            .unwrap();
        let command = rx.recv().await.unwrap();
        let binding = command.round.directory.clone().unwrap();
        assert!(command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)));
        admission.wait().await.unwrap();
        let service = f.source.fleet_mcp().unwrap().unwrap();
        let task = service.send_file(id, Duration::from_secs(30)).unwrap();
        if shutdown {
            f.source.shutdown().await;
        } else {
            assert!(service.cancel(task).unwrap());
        }
        assert!(
            tokio::time::timeout(Duration::from_secs(2), service.wait_current_outcome(task))
                .await
                .unwrap()
                .is_err()
        );
        assert!(binding.life.lock().unwrap().source_guard.is_none());
        assert!(binding.life.lock().unwrap().closed);
        backend.shutdown().await.unwrap();
        f.source.shutdown().await;
    }
}

#[tokio::test]
async fn target_created_after_approval_rejects_activation_without_host_or_target_modification() {
    let f = F::new();
    let (p, s, t) = setup(&f);
    let (_, mut target) = endpoints(&f, p, &s, &t);
    let (backend, _out, _session, mut rx) = f.bind(false);
    let id = Uuid::new_v4();
    let a = target
        .admit_next(id, grant(&target.plan().files()[0]), clock())
        .unwrap();
    let cmd = rx.recv().await.unwrap();
    std::fs::write(t.join("a.bin"), b"other").unwrap();
    let binding = cmd.round.directory.clone().unwrap();
    let err = cmd.approval(&f.target).err().unwrap();
    assert!(!cmd.finish(&f.target, Err(err)));
    assert!(a.wait().await.is_err());
    assert!(binding.life.lock().unwrap().closed);
    assert_eq!(std::fs::read(t.join("a.bin")).unwrap(), b"other");
    assert!(!f.target.fleet_source_guard().unwrap().attached);
    backend.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_endpoint_approval_drives_real_session_tasks_and_receipts() {
    real_session_count(2, false, false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn directory_nine_tasks_share_runtime_and_keep_all_prior_receipts() {
    real_session_count(9, false, false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn directory_seventeen_routes_keep_history_without_recreating_relay() {
    real_session_count(17, false, false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn directory_sixtyfive_files_keep_same_runtime_sessions_and_relay_history() {
    real_session_count(65, false, false).await;
}
fn confirmation(
    catalog: &crate::fleet::directory_catalog::DirectoryCatalog,
    device: &str,
    count: usize,
) -> crate::fleet::directory_catalog::CatalogConfirmation {
    crate::fleet::directory_catalog::CatalogConfirmation {
        max_directories: None,
        file_mtime: None,
        directory_mtime: None,
        catalog_id: catalog.id().into(),
        fleet_id: catalog.options().fleet_id,
        clock_uncertainty_ms: 1,
        directory: ApplyApproval {
            local_device_id: device.into(),
            allow_replace: false,
            max_files: count,
            max_bytes: 200000,
        },
    }
}

#[test]
fn catalog_confirmation_refuses_unapproved_inputs_and_stale_target() {
    use crate::fleet::directory_catalog::{DirectoryCatalog, DraftOptions};
    let f = F::new();
    let (p, _, dst, source, target) = setup_material(&f, 2);
    let now = epoch();
    let draft = |issued_at_ms, deadline_ms| {
        DirectoryCatalog::draft(
            source.clone(),
            target.clone(),
            p.constraints.clone(),
            DraftOptions {
                fleet_id: f.base.job().fleet_id,
                issued_at_ms,
                deadline_ms,
                idempotency_prefix: "confirmation-test".into(),
                chunk_bytes: 65536,
                clock_uncertainty_ms: 1,
                task_timeout_ms: 30000,
                create_missing_directories: false,
                file_mtime: None,
                directory_mtime: None,
            },
        )
        .unwrap()
    };
    let packet = draft(now - 1000, now + 60000).to_bytes().unwrap();
    let cancel = &CancelToken::new();
    for (which, reason) in [
        (0, "reviewed catalog"),
        (1, "reviewed catalog"),
        (2, "clock approval"),
        (3, "device differs"),
        (4, "exceeds local directory approval"),
    ] {
        let catalog = DirectoryCatalog::from_bytes(&packet).unwrap();
        let mut decision = confirmation(&catalog, "dev-b", 2);
        match which {
            0 => decision.catalog_id.push('x'),
            1 => decision.fleet_id = Uuid::new_v4(),
            2 => decision.clock_uncertainty_ms = 2,
            3 => decision.directory.local_device_id = "dev-a".into(),
            4 => decision.directory.max_files = 1,
            _ => unreachable!(),
        }
        let err = catalog
            .confirm_target(&f.target, decision, cancel)
            .err()
            .unwrap();
        assert!(err.to_string().contains(reason), "{err:#}");
    }
    for (issued, deadline) in [(now - 20000, now - 10000), (now + 60000, now + 120000)] {
        let catalog = draft(issued, deadline);
        let decision = confirmation(&catalog, "dev-b", 2);
        let err = catalog
            .confirm_target(&f.target, decision, cancel)
            .err()
            .unwrap();
        assert!(
            err.to_string().contains("fixed directory window"),
            "{err:#}"
        );
    }
    let catalog = DirectoryCatalog::from_bytes(&packet).unwrap();
    let decision = confirmation(&catalog, "dev-b", 2);
    assert!(catalog.confirm_target(&f.target, decision, cancel).is_ok());
    std::fs::write(dst.join("a.bin"), b"unapproved").unwrap();
    let catalog = DirectoryCatalog::from_bytes(&packet).unwrap();
    let decision = confirmation(&catalog, "dev-b", 2);
    let err = catalog
        .confirm_target(&f.target, decision, cancel)
        .err()
        .unwrap();
    assert!(
        err.to_string().contains("stale at local approval"),
        "{err:#}"
    );
    assert_eq!(std::fs::read(dst.join("a.bin")).unwrap(), b"unapproved");
    assert!(!f.target.fleet_source_guard().unwrap().attached);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn directory_target_session_arms_only_from_matching_offer_and_drains_sixtyfive_files() {
    real_session_count(65, true, false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn directory_relay_loads_fixed_catalog_and_drives_sixtyfive_files_without_manual_routes() {
    real_session_count(65, true, true).await;
}

async fn real_session_count(count: usize, lazy_target: bool, relay_catalog: bool) {
    use crate::fleet::{
        inventory::InventoryLimits, journal::JobKey, route_control::ApprovedDataRoutes,
    };
    use crate::{
        relay::Relay,
        transport::{AgentEvent, Credentials},
    };
    use std::time::Duration;
    use tokio::sync::watch;
    let temp = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(&temp.path().join("relay.db"), &url, "PUBLIC ENDPOINT TEST").unwrap();
    let f = F::for_relay(&url);
    let (p, _s, _t, source_raw, target_raw) = setup_material(&f, count);
    let options = crate::fleet::directory_catalog::DraftOptions {
        fleet_id: f.base.job().fleet_id,
        issued_at_ms: epoch() - 1000,
        deadline_ms: epoch() + 300000,
        idempotency_prefix: "catalog-real-session".into(),
        chunk_bytes: 65536,
        clock_uncertainty_ms: 1,
        task_timeout_ms: 30000,
        create_missing_directories: false,
        file_mtime: None,
        directory_mtime: None,
    };
    let generated = crate::fleet::directory_catalog::DirectoryCatalog::draft(
        source_raw,
        target_raw,
        p.constraints.clone(),
        options,
    )
    .unwrap();
    let packet = generated.to_bytes().unwrap();
    let export = std::env::var_os("FERROC_DIRECTORY_CATALOG_EVIDENCE").map(|root| {
        let count = if relay_catalog {
            format!("{count}-relay-catalog")
        } else if lazy_target {
            format!("{count}-lazy")
        } else {
            count.to_string()
        };
        let p = PathBuf::from(root).join(format!("files-{count}"));
        std::fs::create_dir(&p).unwrap();
        std::fs::write(p.join("catalog.json"), &packet).unwrap();
        p
    });
    // Each side reads the same fixed unapproved material; no test-generated
    // per-file sessions, ids or refreshed grant times after this point.
    let catalog = crate::fleet::directory_catalog::DirectoryCatalog::from_bytes(&packet).unwrap();
    let target_catalog =
        crate::fleet::directory_catalog::DirectoryCatalog::from_bytes(&packet).unwrap();
    let reviewed_id = catalog.review().id().to_owned();
    let source_decision = confirmation(&catalog, "dev-a", count);
    let source_catalog =
        crate::fleet::directory_catalog::DirectoryCatalog::from_bytes(&packet).unwrap();
    let target_decision = confirmation(&target_catalog, "dev-b", count);
    let target = target_catalog
        .confirm_target(&f.target, target_decision, &CancelToken::new())
        .unwrap();
    let credentials = |id: &str| Credentials {
        relay_url: url.clone(),
        device_id: id.into(),
        device_token: format!("PUBLIC_DIR_ENDPOINT_{id}"),
        name: id.into(),
        paired_at: "test".into(),
    };
    let ca = credentials("dev-a");
    let cb = credentials("dev-b");
    for c in [&ca, &cb] {
        let hash = crate::relay::hash(&c.device_token);
        relay
            .store
            .put(
                "device",
                &c.device_id,
                &json!({"tokenHash":hash,"paused":false}),
                600,
            )
            .unwrap();
        relay
            .store
            .put("device_token", &hash, &json!({"deviceId":c.device_id}), 600)
            .unwrap();
    }
    let approvals = if relay_catalog {
        let path = temp.path().join("catalog.json");
        let config = temp.path().join("relay-catalog.json");
        std::fs::write(&path, &packet).unwrap();
        let mut body = json!({"version":1,"catalog":path,"catalogId":"different","ttlMs":60000});
        std::fs::write(&config, serde_json::to_vec(&body).unwrap()).unwrap();
        assert!(
            ApprovedDataRoutes::load_directory(&config)
                .err()
                .unwrap()
                .to_string()
                .contains("catalog id differs")
        );
        body["catalogId"] = json!(catalog.id());
        body["ttlMs"] = json!(300001);
        std::fs::write(&config, serde_json::to_vec(&body).unwrap()).unwrap();
        assert!(
            ApprovedDataRoutes::load_directory(&config)
                .err()
                .unwrap()
                .to_string()
                .contains("version/TTL")
        );
        body["ttlMs"] = json!(60000);
        std::fs::write(&config, serde_json::to_vec(&body).unwrap()).unwrap();
        ApprovedDataRoutes::load_directory(&config).unwrap()
    } else {
        ApprovedDataRoutes::empty()
    };
    let (router, routes) = relay.clone().router_with_local_route_approvals(approvals);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (stop, stopped) = watch::channel(false);
    let (ready_a, mut ar) = watch::channel(false);
    let (ready_b, mut br) = watch::channel(false);
    let (target_drained, drained) = tokio::sync::oneshot::channel();
    let target_drained = std::sync::Mutex::new(Some(target_drained));
    let a_session = {
        let rt = f.source.clone();
        let cfg = f.a.clone();
        let end = stopped.clone();
        tokio::spawn(async move {
            crate::transport::run_with_setup_observed_until(
                rt,
                &ca,
                &cfg,
                true,
                &move |e| {
                    if matches!(e, AgentEvent::Connected) {
                        let _ = ready_a.send(true);
                    }
                },
                end,
            )
            .await
        })
    };
    let (mut local_target, session_target) = if lazy_target {
        (None, Some(target))
    } else {
        (Some(target), None)
    };
    let b_session = {
        let rt = f.target.clone();
        let cfg = f.b.clone();
        tokio::spawn(async move {
            let connected = move |event| match event {
                AgentEvent::Connected => {
                    let _ = ready_b.send(true);
                }
                AgentEvent::DirectoryTargetDrained => {
                    let signal = target_drained
                        .lock()
                        .unwrap()
                        .take()
                        .expect("duplicate target drain");
                    let _ = signal.send(());
                }
                _ => {}
            };
            if let Some(target) = session_target {
                Box::pin(crate::transport::run_with_directory_target_until(
                    rt, &cb, &cfg, target, &connected, stopped,
                ))
                .await
            } else {
                Box::pin(crate::transport::run_with_setup_observed_until(
                    rt, &cb, &cfg, true, &connected, stopped,
                ))
                .await
            }
        })
    };
    let result: Result<Vec<_>> = async {
        tokio::time::timeout(Duration::from_secs(15), async {
            if !*ar.borrow() {
                ar.changed().await?;
            }
            if !*br.borrow() {
                br.changed().await?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        let service = f.source.fleet_mcp()?.unwrap();
        let route_parent = if count > 16 && !relay_catalog {
            Some(routes.approve_directory(&reviewed_id, catalog.plan(), "dev-a", "dev-b")?)
        } else {
            None
        };
        let mut source =
            source_catalog.confirm_source(&f.source, source_decision, &CancelToken::new())?;
        let mut receipts = vec![];
        for i in 0..count {
            let (id, g) = catalog.member(i)?;
            let before = service.task_table().snapshots()?.len();
            if let Some(target) = local_target.as_mut() {
                let target_admission = target.arm_next()?.unwrap();
                assert_eq!(target_admission.round_id(), id);
                assert_eq!(
                    tokio::time::timeout(Duration::from_secs(5), target_admission.wait()).await??,
                    LocalRoundActivation::TargetArmed
                );
            } else {
                assert!(f.b.local_round_registry().lookup(id).is_err());
            }
            assert!(service.send_file(id, Duration::from_secs(30)).is_err());
            assert_eq!(service.task_table().snapshots()?.len(), before);
            if let Some(parent) = &route_parent {
                if lazy_target {
                    tokio::time::timeout(Duration::from_secs(10), async {
                        while !parent.previous_pair_drained()? {
                            tokio::task::yield_now().await;
                        }
                        Ok::<_, anyhow::Error>(())
                    })
                    .await??;
                }
                parent.approve_next(id, g.clone(), Duration::from_secs(60))?;
            } else if !relay_catalog {
                routes.approve_fresh(id, "dev-a", "dev-b", g.clone(), Duration::from_secs(60))?;
            }
            let status = source.run_next(&CancelToken::new()).await?;
            assert_eq!(status.settled, i + 1);
            assert_eq!(
                status.state,
                if i + 1 < count {
                    crate::fleet::sync_run::RunState::Running
                } else {
                    crate::fleet::sync_run::RunState::Complete
                }
            );
            let receipt = source.ledger().entries()[i].receipt().unwrap().clone();
            assert_eq!(receipt.size, g.job().bytes_total);
            assert_eq!(receipt.sha256, g.job().sha256);
            assert_eq!(
                std::fs::read(&g.job().source_path)?,
                std::fs::read(&g.job().destination_path)?
            );
            if !lazy_target {
                tokio::time::timeout(Duration::from_secs(10), async {
                    while f.target.fleet_source_guard()?.attached {
                        tokio::task::yield_now().await;
                    }
                    Ok::<_, anyhow::Error>(())
                })
                .await??;
            }
            let round = f.a.local_round_registry().lookup(id)?;
            assert!(
                round
                    .directory
                    .as_ref()
                    .unwrap()
                    .life
                    .lock()
                    .unwrap()
                    .source_guard
                    .is_none()
            );
            receipts.push((g, receipt));
        }
        if lazy_target {
            tokio::time::timeout(Duration::from_secs(10), drained).await??;
        }
        let tasks = service.task_table().snapshots()?;
        assert_eq!(tasks.len(), count);
        for task in tasks {
            assert_eq!(
                task.phase,
                crate::fleet::transfer_tasks::TaskPhase::PeerReportedCompleted
            );
            assert!(service.task_table().forget_finished(task.id).is_err());
        }
        if let Some(parent) = &route_parent {
            assert!(
                parent
                    .approve_next(
                        Uuid::new_v4(),
                        receipts[0].0.clone(),
                        Duration::from_secs(60)
                    )
                    .is_err()
            );
            parent.stop()?;
        }
        Ok(receipts)
    }
    .await;
    let _ = stop.send(true);
    let sa = tokio::time::timeout(Duration::from_secs(12), a_session).await;
    let sb = tokio::time::timeout(Duration::from_secs(12), b_session).await;
    routes.stop().unwrap();
    server.abort();
    let _ = server.await;
    sa.unwrap().unwrap().unwrap();
    sb.unwrap().unwrap().unwrap();
    let receipts = result.unwrap();
    let host = f
        .target
        .open_fleet_host(
            &f.root.path().join("work/host.db"),
            InventoryLimits::default(),
        )
        .unwrap();
    let mut original_observations = vec![];
    for (g, receipt) in &receipts {
        let row = host.get(&JobKey::from_job(g.job())).unwrap().unwrap();
        assert_eq!(row.receipt(), Some(receipt));
        assert!(row.stage().is_none());
        original_observations
            .push(json!({"job":g.job(),"sourceReceipt":receipt,"targetSqlReceipt":row.receipt()}));
    }
    assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    host.close().unwrap();
    f.source.shutdown().await;
    f.target.shutdown().await;
    if let Some(export) = export {
        std::fs::write(
            export.join("observations.json"),
            serde_json::to_vec_pretty(&original_observations).unwrap(),
        )
        .unwrap();
        let db = f.root.path().join("work/host.db");
        for suffix in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{suffix}", db.display()));
            if p.exists() {
                std::fs::copy(p, export.join(format!("host.db{suffix}"))).unwrap();
            }
        }
        let files = export.join("target-files");
        std::fs::create_dir(&files).unwrap();
        for (i, (g, _)) in receipts.iter().enumerate() {
            std::fs::copy(&g.job().destination_path, files.join(format!("{i:04}.bin"))).unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
#[path = "directory_target_cli_tests.rs"]
mod target_cli;

#[cfg(target_os = "linux")]
#[path = "directory_source_cli_tests.rs"]
mod source_cli;
