use super::*;
use crate::{
    config::Policy,
    fleet::{
        identity::{EndpointSlot, PeerApproval, Protection},
        issuance::{ProposalOptions, propose},
        job::JOB_VERSION,
        setup_agent::{SetupBackend, SetupOutbox},
        setup_config::SetupProvision,
    },
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::Path;
use zeroize::Zeroizing;
pub(crate) struct F {
    pub(crate) root: tempfile::TempDir,
    pub(crate) source: Arc<Runtime>,
    pub(crate) target: Arc<Runtime>,
    pub(crate) a: Arc<SetupProvision>,
    pub(crate) b: Arc<SetupProvision>,
    pub(crate) base: ValidatedGrant,
}
fn wrap() -> Protection {
    Protection::supplied_key(Zeroizing::new([0x11; 32])).unwrap()
}
impl F {
    pub(crate) fn new() -> Self {
        Self::for_relay("https://relay.example")
    }
    pub(crate) fn for_relay(url: &str) -> Self {
        static ENV: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        ENV.get_or_init(|| unsafe {
            std::env::set_var("FERROC_NATIVE_ROUND_TEST_KEY", "11".repeat(32));
        });
        let root = tempfile::tempdir().unwrap();
        let fleet = Uuid::new_v4();
        let a = IdentityStore::create(&root.path().join("a"), wrap(), fleet, "dev-a").unwrap();
        let b = IdentityStore::create(&root.path().join("b"), wrap(), fleet, "dev-b").unwrap();
        let ka = a.create_identity().unwrap();
        let kb = b.create_identity().unwrap();
        let fa = a.local_fingerprint().unwrap();
        let fb = b.local_fingerprint().unwrap();
        a.enroll_peer(
            PeerApproval::verify(fleet, "dev-b", kb.public(), &fb).unwrap(),
            "peer-b",
            1,
        )
        .unwrap();
        b.enroll_peer(
            PeerApproval::verify(fleet, "dev-a", ka.public(), &fa).unwrap(),
            "peer-a",
            1,
        )
        .unwrap();
        a.set_peer_endpoint("dev-b", EndpointSlot::Primary, url, &fb)
            .unwrap();
        b.set_peer_endpoint("dev-a", EndpointSlot::Primary, url, &fa)
            .unwrap();
        let work = root.path().join("work");
        crate::fleet::identity::make_directory(&work).unwrap();
        drop(crate::fleet::identity::new_private(&work.join("host.db")).unwrap());
        std::fs::write(work.join("s.bin"), b"abc").unwrap();
        let now = system_now().unwrap();
        let job = json!({"version":JOB_VERSION,"fleetId":fleet,"sourceDevice":super::super::protocol::device_digest("dev-a").unwrap(),"targetDevice":super::super::protocol::device_digest("dev-b").unwrap(),"transferId":Uuid::new_v4(),"fileId":Uuid::new_v4(),"sourcePath":work.join("s.bin").to_str().unwrap(),"destinationPath":work.join("d.bin").to_str().unwrap(),"bytesTotal":3,"sha256":Sha256::digest(b"abc").to_vec(),"overwrite":false,"route":"relayOnly","deadlineMs":now+900000,"idempotencyKey":"native-base"});
        let round = json!({"id":Uuid::new_v4(),"role":"source","job":job,"sourceSession":Uuid::new_v4(),"targetSession":Uuid::new_v4(),"chunkBytes":65536,"leaseMs":120000,"issuedAtMs":now-2000,"authorizationId":Uuid::new_v4(),"keyEpoch":Uuid::new_v4()});
        let mut value = json!({"version":2,"identityStore":root.path().join("a"),"fleet":fleet,"device":"dev-a","protection":{"kind":"suppliedKeyEnv","name":"FERROC_NATIVE_ROUND_TEST_KEY"},"peer":{"device":"dev-b","fingerprint":fb.hex(),"slot":"primary","profile":"singleOwner"},"rounds":[round],"dataRoutes":true,"leaseAuthority":{"kind":"singleOwnerSystemClock","uncertaintyMs":1},"transfer":{"windowChunks":4,"mcp":true,"hostDb":work.join("host.db")}});
        let pa = root.path().join("a.json");
        std::fs::write(&pa, serde_json::to_vec(&value).unwrap()).unwrap();
        let ap = Arc::new(SetupProvision::load(&pa, "dev-a").unwrap());
        value["identityStore"] = json!(root.path().join("b"));
        value["device"] = json!("dev-b");
        value["peer"]["device"] = json!("dev-a");
        value["peer"]["fingerprint"] = json!(fa.hex());
        value["rounds"][0]["role"] = json!("target");
        value["transfer"]["mcp"] = json!(false);
        #[cfg(target_os = "linux")]
        {
            value["transfer"]["linuxAnonymousStage"] = json!(true);
        }
        let pb = root.path().join("b.json");
        std::fs::write(&pb, serde_json::to_vec(&value).unwrap()).unwrap();
        let bp = Arc::new(SetupProvision::load(&pb, "dev-b").unwrap());
        let base = ap.rounds().unwrap().pop().unwrap().2.proposal;
        let source = Arc::new(Runtime::new(
            Policy::new(vec![work.clone()], false).unwrap(),
        ));
        let target = Arc::new(Runtime::new(
            Policy::new(vec![work.clone()], false).unwrap(),
        ));
        source.open_fleet_mcp(ap.clone(), 8).unwrap();
        Self {
            root,
            source,
            target,
            a: ap,
            b: bp,
            base,
        }
    }
    pub(crate) fn fresh(&self, seed: usize) -> ValidatedGrant {
        let mut job = self.base.job().clone();
        job.transfer_id = Uuid::new_v4();
        job.file_id = Uuid::new_v4();
        job.idempotency_key = format!("native-fresh-{seed}");
        propose(
            job,
            ProposalOptions {
                source_session: Uuid::new_v4(),
                target_session: Uuid::new_v4(),
                profile: LeaseProfile::SingleOwner,
                issued_at_ms: system_now().unwrap() - 1000,
                lease_ms: 120000,
                chunk_bytes: 65536,
            },
        )
        .unwrap()
    }
    pub(crate) fn bind(
        &self,
        source: bool,
    ) -> (
        SetupBackend,
        SetupOutbox,
        LocalRoundSession,
        mpsc::Receiver<LocalActivation>,
    ) {
        let (runtime, config, device) = if source {
            (&self.source, &self.a, "dev-a")
        } else {
            (&self.target, &self.b, "dev-b")
        };
        let (backend, outbox) = runtime.open_fleet_setup(device, 4).unwrap();
        let (scope, commands) = runtime
            .bind_fleet_local_rounds(config, backend.scope(), "https://relay.example")
            .unwrap();
        (backend, outbox, scope, commands)
    }
    fn approve(
        &self,
        id: Uuid,
        grant: ValidatedGrant,
        source: bool,
    ) -> Result<LocalRoundAdmission> {
        let (runtime, role) = if source {
            (&self.source, RoleFile::Source)
        } else {
            (&self.target, RoleFile::Target)
        };
        runtime.approve_fleet_fresh_round(
            id,
            role,
            grant,
            ApprovedLocalClock::single_owner_system_clock(1).unwrap(),
        )
    }
}
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn native_rounds_added_after_real_sessions_start_reach_authenticated_receipts() -> Result<()>
{
    use crate::{
        fleet::{
            inventory::InventoryLimits, journal::JobKey, mcp_transfer::TransferRequest,
            route_control::ApprovedDataRoutes,
        },
        relay::Relay,
        transport::{AgentEvent, Credentials},
    };
    use std::time::Duration;
    let relay_root = tempfile::tempdir()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let relay = Relay::new(
        &relay_root.path().join("relay.db"),
        &url,
        "PUBLIC NATIVE ROUND TEST ADMIN",
    )?;
    let f = F::for_relay(&url);
    let credentials = |id: &str| Credentials {
        relay_url: url.clone(),
        device_id: id.into(),
        device_token: format!("PUBLIC_NATIVE_ROUND_{id}"),
        name: id.into(),
        paired_at: "test".into(),
    };
    let ca = credentials("dev-a");
    let cb = credentials("dev-b");
    for c in [&ca, &cb] {
        let hash = crate::relay::hash(&c.device_token);
        relay.store.put(
            "device",
            &c.device_id,
            &json!({"tokenHash":hash,"paused":false}),
            600,
        )?;
        relay
            .store
            .put("device_token", &hash, &json!({"deviceId":c.device_id}), 600)?;
    }
    let (router, route_approval) = relay
        .clone()
        .router_with_local_route_approvals(ApprovedDataRoutes::empty());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (stop, stopped) = watch::channel(false);
    let (ready_a, mut a_ready) = watch::channel(false);
    let (ready_b, mut b_ready) = watch::channel(false);
    let mut source_session = {
        let runtime = f.source.clone();
        let config = f.a.clone();
        let stop = stopped.clone();
        tokio::spawn(async move {
            let observe = move |event| {
                if matches!(event, AgentEvent::Connected) {
                    let _ = ready_a.send(true);
                }
            };
            crate::transport::run_with_setup_observed_until(
                runtime, &ca, &config, true, &observe, stop,
            )
            .await
        })
    };
    let mut target_session = {
        let runtime = f.target.clone();
        let config = f.b.clone();
        let stop = stopped;
        tokio::spawn(async move {
            let observe = move |event| {
                if matches!(event, AgentEvent::Connected) {
                    let _ = ready_b.send(true);
                }
            };
            crate::transport::run_with_setup_observed_until(
                runtime, &cb, &config, true, &observe, stop,
            )
            .await
        })
    };
    let result: Result<Vec<_>> = async {
        tokio::time::timeout(Duration::from_secs(15), async {
            if !*a_ready.borrow() {
                a_ready.changed().await?;
            }
            if !*b_ready.borrow() {
                b_ready.changed().await?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await
        .context("native sessions did not connect")??;
        let service = f
            .source
            .fleet_mcp()?
            .context("source MCP attachment missing")?;
        let mut receipts = Vec::new();
        for (index, size) in [3usize, 131073].into_iter().enumerate() {
            let bytes = (0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>();
            std::fs::write(&f.base.job().source_path, &bytes)?;
            // Exercise the operator handoff: no fixture-generated sessions, grant,
            // epoch or request fields. Each role still explicitly admits its card.
            let input_path = f.root.path().join(format!("request-{index}.json"));
            let input = json!({"version":1,"fleetId":f.base.job().fleet_id,
                "sourceDeviceId":"dev-a","targetDeviceId":"dev-b",
                "sourcePath":f.base.job().source_path,
                "destinationPath":f.root.path().join("work").join(format!("dynamic-{index}.bin")),
                "bytesTotal":size,"sha256":format!("{:x}",Sha256::digest(&bytes)),
                "idempotencyKey":format!("operator-live-{index}"),"timeoutMs":120000,"clockUncertaintyMs":1});
            std::fs::write(&input_path, serde_json::to_vec(&input)?)?;
            let draft = crate::fleet::operator_approval::draft_request(&input_path)?;
            let source_card = f.root.path().join(format!("source-card-{index}.json"));
            let target_card = f.root.path().join(format!("target-card-{index}.json"));
            std::fs::write(&source_card, serde_json::to_vec(&draft["sourceCard"])?)?;
            std::fs::write(&target_card, serde_json::to_vec(&draft["targetCard"])?)?;
            let round: crate::fleet::setup_config::RoundFile = serde_json::from_value(draft["sourceCard"]["round"].clone())?;
            let grant = round.materialize(LeaseProfile::SingleOwner)?;
            let id = round.id;
            let routes_path = f.root.path().join(format!("routes-{index}.json"));
            std::fs::write(&routes_path, serde_json::to_vec(&draft["relayConfig"])?)?;
            ApprovedDataRoutes::load(&routes_path)?;
            let generated_request: TransferRequest = serde_json::from_value(draft["sendFile"]["arguments"].clone())?;
            let request = || generated_request.clone();
            let before = service.task_table().snapshots()?.len();
            assert!(service.send_file_request(request()).is_err());
            assert_eq!(service.task_table().snapshots()?.len(), before);
            assert!(!Path::new(&grant.job().destination_path).exists());
            let target = crate::fleet::operator_approval::ApprovalCandidate::load(&target_card)?
                .admit(&f.target)?;
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(5), target.wait()).await??,
                LocalRoundActivation::TargetArmed
            );
            // Even an armed target does not approve a source request.
            assert!(service.send_file_request(request()).is_err());
            assert_eq!(service.task_table().snapshots()?.len(), before);
            let source = crate::fleet::operator_approval::ApprovalCandidate::load(&source_card)?
                .admit(&f.source)?;
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(5), source.wait()).await??,
                LocalRoundActivation::SourceSelectable
            );
            route_approval.approve_fresh(
                id,
                "dev-a",
                "dev-b",
                grant.clone(),
                Duration::from_secs(60),
            )?;
            let task = service.send_file_request(request())?;
            let observed = tokio::time::timeout(
                Duration::from_secs(35),
                service.wait_current_completion(task),
            )
            .await??;
            let snapshot = service.get(task)?;
            assert_eq!(snapshot.transfer_id, grant.job().transfer_id);
            assert_eq!(snapshot.file_id, grant.job().file_id);
            assert_eq!(observed.receipt().size, size as u64);
            assert_eq!(observed.receipt().sha256, grant.job().sha256);
            assert_eq!(std::fs::read(&grant.job().destination_path)?, bytes);
            // A source COMMIT_ACK observation is not proof that the target
            // pump has returned. Wait for the real target Host to be released
            // before another target job or fixture shutdown can race that pump.
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    if !f.target.fleet_source_guard()?.attached {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
                Ok::<_, anyhow::Error>(())
            })
            .await
            .context("target Host did not drain after acknowledged receipt")??;
            eprintln!("NATIVE_FRESH_TARGET_HOST_RELEASED bytes={size}");
            receipts.push((grant, observed.receipt().clone()));
            eprintln!("NATIVE_FRESH_CURRENT_SESSION_RECEIPT bytes={size}");
        }
        Ok(receipts)
    }
    .await;
    let _ = stop.send(true);
    let source_end = tokio::time::timeout(Duration::from_secs(10), &mut source_session).await;
    if source_end.is_err() {
        source_session.abort();
        let _ = source_session.await;
    }
    let target_end = tokio::time::timeout(Duration::from_secs(10), &mut target_session).await;
    if target_end.is_err() {
        target_session.abort();
        let _ = target_session.await;
    }
    route_approval.stop()?;
    server.abort();
    let _ = server.await;
    let receipts = match result {
        Ok(v) => v,
        Err(e) => {
            let path = f.root.keep();
            return Err(e.context(format!("native fixture retained at {}", path.display())));
        }
    };
    source_end
        .context("source session stop deadline")?
        .context("source session join")??;
    target_end
        .context("target session stop deadline")?
        .context("target session join")??;
    let host = f.target.open_fleet_host(
        &f.root.path().join("work/host.db"),
        InventoryLimits::default(),
    )?;
    for (grant, receipt) in receipts {
        let row = host
            .get(&JobKey::from_job(grant.job()))?
            .context("target SQL row absent")?;
        assert_eq!(row.receipt(), Some(&receipt));
        assert!(row.stage().is_none());
    }
    assert_eq!(host.inventory()?.recorded_usage(), (0, 0));
    host.close()?;
    f.source.shutdown_fleet_host().await?;
    f.target.shutdown_fleet_host().await?;
    Ok(())
}

#[tokio::test]
async fn native_pending_endpoint_change_refuses_activation_before_task_registration() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    let id = Uuid::new_v4();
    let receipt = f.approve(id, f.fresh(701), true).unwrap();
    let command = commands.recv().await.unwrap();
    let registry = f.a.local_round_registry();
    registry
        .identity
        .set_peer_endpoint(
            "dev-b",
            EndpointSlot::Primary,
            "https://changed-relay.example",
            &registry.peer.fingerprint,
        )
        .unwrap();
    assert!(
        command.approval(&f.source).is_err(),
        "queued decision must recheck the current endpoint"
    );
    drop(command);
    assert!(receipt.wait().await.is_err());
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
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_pending_revocation_refuses_ack_and_retains_spent_record() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    let id = Uuid::new_v4();
    let grant = f.fresh(702);
    let receipt = f.approve(id, grant.clone(), true).unwrap();
    let command = commands.recv().await.unwrap();
    let registry = f.a.local_round_registry();
    assert!(
        registry
            .identity
            .revoke_peer("dev-b", &registry.peer.fingerprint)
            .unwrap()
    );
    assert!(
        !command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)),
        "revoked peer cannot become selectable from the queued decision"
    );
    assert!(receipt.wait().await.is_err());
    assert!(registry.source(id).is_err());
    assert!(matches!(
        registry.state.lock().unwrap().entries[&id].mode,
        Mode::Spent
    ));
    f.source.shutdown_fleet_host().await.unwrap();
}

#[tokio::test]
async fn native_retired_mcp_receiver_cannot_reserve_a_new_source_round() {
    let f = F::new();
    let (_backend, _outbox, _scope, _commands) = f.bind(true);
    let registry = f.a.local_round_registry();
    let before = registry.state.lock().unwrap().entries.len();
    f.source
        .fleet_mcp()
        .unwrap()
        .unwrap()
        .stop_session()
        .await
        .unwrap();
    assert!(f.approve(Uuid::new_v4(), f.fresh(703), true).is_err());
    assert_eq!(registry.state.lock().unwrap().entries.len(), before);
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_source_admission_does_not_arm_an_unapproved_target() {
    let f = F::new();
    let (source, mut outgoing, _scope, mut commands) = f.bind(true);
    let (target, _outgoing, _other_scope, _other_commands) = f.bind(false);
    let id = Uuid::new_v4();
    let receipt = f.approve(id, f.fresh(704), true).unwrap();
    let command = commands.recv().await.unwrap();
    let local = command.approval(&f.source).unwrap();
    assert!(command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)));
    receipt.wait().await.unwrap();
    let waiter = source.start_source(id, local).unwrap();
    let emission = tokio::time::timeout(std::time::Duration::from_secs(5), outgoing.recv())
        .await
        .unwrap()
        .unwrap();
    let wire = emission.wire_frame().unwrap();
    let envelope = json!({"type":"fleetSetup","id":id,"fromDevice":"dev-a","stage":"offer","payload":wire["request"]["payload"]});
    assert!(target.receive(&envelope.to_string()).is_err());
    assert!(f.b.local_round_registry().lookup(id).is_err());
    assert!(!Path::new(&f.base.job().destination_path).exists());
    drop(emission);
    source.shutdown().await.unwrap();
    target.shutdown().await.unwrap();
    assert!(waiter.await.unwrap().is_err());
    f.source.shutdown_fleet_host().await.unwrap();
    f.target.shutdown_fleet_host().await.unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn native_duplicate_approval_racing_shutdown_never_reopens_or_creates_tasks() {
    let f = F::new();
    let (_backend, _outbox, _scope, _commands) = f.bind(true);
    let id = Uuid::new_v4();
    let grant = f.fresh(705);
    let barrier = Arc::new(tokio::sync::Barrier::new(3));
    let mut attempts = Vec::new();
    for _ in 0..2 {
        let runtime = f.source.clone();
        let proposal = grant.clone();
        let barrier = barrier.clone();
        attempts.push(tokio::spawn(async move {
            let clock = ApprovedLocalClock::single_owner_system_clock(1).unwrap();
            barrier.wait().await;
            runtime.approve_fleet_fresh_round(id, RoleFile::Source, proposal, clock)
        }));
    }
    let runtime = f.source.clone();
    let stopped = tokio::spawn(async move {
        barrier.wait().await;
        runtime.shutdown_fleet_host().await.unwrap()
    });
    let mut accepted = Vec::new();
    for attempt in attempts {
        if let Ok(receipt) = attempt.await.unwrap() {
            accepted.push(receipt);
        }
    }
    stopped.await.unwrap();
    assert!(accepted.len() <= 1);
    let registry = f.a.local_round_registry();
    {
        let state = registry.state.lock().unwrap();
        assert!(state.closed);
        assert_eq!(state.entries.len(), 1 + accepted.len());
        assert!(
            state
                .entries
                .values()
                .filter(|e| e.round.dynamic)
                .all(|e| matches!(e.mode, Mode::Spent))
        );
    }
    for receipt in accepted {
        assert!(receipt.wait().await.is_err());
    }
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
    assert!(f.approve(id, grant, true).is_err());
}

#[tokio::test]
async fn native_runtime_scope_refuses_activation_from_another_runtime() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    let receipt = f.approve(Uuid::new_v4(), f.fresh(100), true).unwrap();
    let command = commands.recv().await.unwrap();
    assert!(!command.finish(&f.target, Ok(LocalRoundActivation::SourceSelectable)));
    assert!(receipt.wait().await.is_err());
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_runtime_scope_preserves_static_provision_reuse_without_dynamic_jobs() {
    let f = F::new();
    let (old_backend, _outbox, mut old_scope, _commands) = f.bind(true);
    old_scope.close();
    old_backend.shutdown().await.unwrap();
    f.source.shutdown_fleet_host().await.unwrap();
    let runtime = Arc::new(Runtime::new(
        Policy::new(vec![f.root.path().join("work")], false).unwrap(),
    ));
    runtime.open_fleet_mcp(f.a.clone(), 8).unwrap();
    let (backend, _outbox) = runtime.open_fleet_setup("dev-a", 4).unwrap();
    let (_scope, _commands) = runtime
        .bind_fleet_local_rounds(&f.a, backend.scope(), "https://relay.example")
        .unwrap();
    assert_eq!(f.a.rounds().unwrap().len(), 1);
    runtime.shutdown_fleet_host().await.unwrap();
}

#[tokio::test]
async fn native_source_requires_real_activation_before_request_selection() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    let id = Uuid::new_v4();
    let grant = f.fresh(1);
    let mcp = f.source.fleet_mcp().unwrap().unwrap();
    assert!(
        mcp.send_file(id, std::time::Duration::from_secs(30))
            .is_err()
    );
    let receipt = f.approve(id, grant, true).unwrap();
    assert_eq!(receipt.round_id(), id);
    assert!(
        mcp.send_file(id, std::time::Duration::from_secs(30))
            .is_err()
    );
    let command = commands.recv().await.unwrap();
    assert_eq!(
        command.round.proposal.digest(),
        f.a.local_round_registry().state.lock().unwrap().entries[&id]
            .round
            .proposal
            .digest()
    );
    assert!(command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)));
    assert_eq!(
        receipt.wait().await.unwrap(),
        LocalRoundActivation::SourceSelectable
    );
    let task = mcp
        .send_file(id, std::time::Duration::from_secs(30))
        .unwrap();
    assert_eq!(
        mcp.get(task).unwrap().transfer_id,
        f.a.local_round_registry()
            .source(id)
            .unwrap()
            .proposal
            .job()
            .transfer_id
    );
    assert!(mcp.cancel(task).unwrap());
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_target_ack_follows_backend_arm_and_creates_no_file() {
    let f = F::new();
    let (backend, _outbox, _scope, mut commands) = f.bind(false);
    let id = Uuid::new_v4();
    let receipt = f.approve(id, f.fresh(2), false).unwrap();
    let command = commands.recv().await.unwrap();
    let waiter = backend
        .arm_target(id, command.approval(&f.target).unwrap())
        .unwrap();
    assert!(command.finish(&f.target, Ok(LocalRoundActivation::TargetArmed)));
    assert_eq!(
        receipt.wait().await.unwrap(),
        LocalRoundActivation::TargetArmed
    );
    assert!(!Path::new(&f.base.job().destination_path).exists());
    backend.shutdown().await.unwrap();
    assert!(waiter.await.unwrap().is_err());
    f.target.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_wrong_runtime_role_path_and_anchor_refuse_before_reservation() {
    let f = F::new();
    let (_backend, _outbox, _scope, _commands) = f.bind(true);
    let registry = f.a.local_round_registry();
    let before = registry.state.lock().unwrap().entries.len();
    let grant = f.fresh(3);
    assert!(
        f.target
            .approve_fleet_fresh_round(
                Uuid::new_v4(),
                RoleFile::Source,
                grant.clone(),
                ApprovedLocalClock::single_owner_system_clock(1).unwrap()
            )
            .is_err()
    );
    assert!(
        f.source
            .approve_fleet_fresh_round(
                Uuid::new_v4(),
                RoleFile::Target,
                grant,
                ApprovedLocalClock::single_owner_system_clock(1).unwrap()
            )
            .is_err()
    );
    let mut bad = f.fresh(4).job().clone();
    bad.source_path = if cfg!(windows) {
        "Z:\\outside-native-policy\\s.bin".into()
    } else {
        "/outside-native-policy/s.bin".into()
    };
    let wrong = propose(
        bad,
        ProposalOptions {
            source_session: Uuid::new_v4(),
            target_session: Uuid::new_v4(),
            profile: LeaseProfile::SingleOwner,
            issued_at_ms: system_now().unwrap() - 1000,
            lease_ms: 120000,
            chunk_bytes: 65536,
        },
    )
    .unwrap();
    assert!(f.approve(Uuid::new_v4(), wrong, true).is_err());
    let grant = f.fresh(5);
    let mut raw = grant.grant().clone();
    raw.issued_at_ms = system_now().unwrap() + 10000;
    raw.expires_at_ms = raw.issued_at_ms + 120000;
    let future = raw
        .validate_for_profile(grant.job().clone(), LeaseProfile::SingleOwner)
        .unwrap();
    assert!(f.approve(Uuid::new_v4(), future, true).is_err());
    assert_eq!(registry.state.lock().unwrap().entries.len(), before);
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_queue_full_reserves_no_extra_record_and_dropped_commands_are_spent() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    let mut receipts = Vec::new();
    for i in 0..COMMANDS {
        receipts.push(f.approve(Uuid::new_v4(), f.fresh(i), true).unwrap());
    }
    let registry = f.a.local_round_registry();
    assert_eq!(registry.state.lock().unwrap().entries.len(), 1 + COMMANDS);
    assert!(f.approve(Uuid::new_v4(), f.fresh(9), true).is_err());
    assert_eq!(registry.state.lock().unwrap().entries.len(), 1 + COMMANDS);
    for _ in 0..COMMANDS {
        drop(commands.recv().await.unwrap());
    }
    for receipt in receipts {
        assert!(receipt.wait().await.is_err());
    }
    assert!(
        registry
            .state
            .lock()
            .unwrap()
            .entries
            .values()
            .filter(|e| e.round.dynamic)
            .all(|e| matches!(e.mode, Mode::Spent))
    );
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_disconnect_never_replays_or_reanchors_an_existing_job() {
    let f = F::new();
    let (backend, _outbox, mut scope, mut commands) = f.bind(true);
    let id = Uuid::new_v4();
    let grant = f.fresh(10);
    let digest = grant.digest();
    let receipt = f.approve(id, grant.clone(), true).unwrap();
    assert!(
        commands
            .recv()
            .await
            .unwrap()
            .finish(&f.source, Ok(LocalRoundActivation::SourceSelectable))
    );
    receipt.wait().await.unwrap();
    assert_eq!(f.a.rounds().unwrap().len(), 1);
    scope.close();
    backend.shutdown().await.unwrap();
    assert!(f.a.local_round_registry().source(id).is_err());
    let (_b, _o, _s, mut next) = f.bind(true);
    assert!(f.approve(id, grant.clone(), true).is_err());
    assert!(f.approve(Uuid::new_v4(), grant, true).is_err());
    assert_eq!(
        f.a.local_round_registry().state.lock().unwrap().entries[&id]
            .round
            .proposal
            .digest(),
        digest
    );
    let other = f.approve(Uuid::new_v4(), f.fresh(11), true).unwrap();
    drop(next.recv().await.unwrap());
    assert!(other.wait().await.is_err());
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_stop_rejects_pending_observer_activation_and_new_admission() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    let id = Uuid::new_v4();
    let receipt = f.approve(id, f.fresh(12), true).unwrap();
    let command = commands.recv().await.unwrap();
    f.source.shutdown_fleet_host().await.unwrap();
    assert!(!command.finish(&f.source, Ok(LocalRoundActivation::SourceSelectable)));
    assert!(receipt.wait().await.is_err());
    assert!(f.approve(Uuid::new_v4(), f.fresh(13), true).is_err());
}
#[tokio::test]
async fn native_spent_history_is_bounded_and_never_evicted() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    for i in 1..HISTORY {
        let r = f.approve(Uuid::new_v4(), f.fresh(i), true).unwrap();
        commands
            .recv()
            .await
            .unwrap()
            .finish(&f.source, Ok(LocalRoundActivation::SourceSelectable));
        r.wait().await.unwrap();
    }
    assert_eq!(
        f.a.local_round_registry()
            .state
            .lock()
            .unwrap()
            .entries
            .len(),
        HISTORY
    );
    assert!(f.approve(Uuid::new_v4(), f.fresh(HISTORY), true).is_err());
    assert_eq!(
        f.a.local_round_registry()
            .state
            .lock()
            .unwrap()
            .entries
            .len(),
        HISTORY
    );
    f.source.shutdown_fleet_host().await.unwrap();
}
#[tokio::test]
async fn native_source_cannot_arm_target_by_role_substitution_or_batch_itself() {
    let f = F::new();
    let (_backend, _outbox, _scope, mut commands) = f.bind(true);
    let id = Uuid::new_v4();
    let receipt = f.approve(id, f.fresh(15), true).unwrap();
    assert!(
        !commands
            .recv()
            .await
            .unwrap()
            .finish(&f.source, Ok(LocalRoundActivation::TargetArmed))
    );
    assert!(receipt.wait().await.is_err());
    let id = Uuid::new_v4();
    let receipt = f.approve(id, f.fresh(16), true).unwrap();
    commands
        .recv()
        .await
        .unwrap()
        .finish(&f.source, Ok(LocalRoundActivation::SourceSelectable));
    receipt.wait().await.unwrap();
    let mcp = f.source.fleet_mcp().unwrap().unwrap();
    assert!(
        mcp.sync_dir(&[id], std::time::Duration::from_secs(30))
            .is_err()
    );
    assert!(!Path::new(&f.base.job().destination_path).exists());
    f.source.shutdown_fleet_host().await.unwrap();
}
