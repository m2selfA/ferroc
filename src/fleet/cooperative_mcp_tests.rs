use super::*;
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_fresh_checkpoint_cancel_retains_actual_checkpoint_and_full_debt() -> anyhow::Result<()>
{
    Box::pin(real_mcp(true, true)).await
}
use crate::{
    fleet::{
        identity::{IdentityStore, make_directory, new_private},
        journal::Snapshot,
        route_control::ApprovedDataRoutes,
        state::Phase,
    },
    relay::Relay,
    transport::{self, AgentEvent, Credentials},
};
async fn call(
    mcp: &mut crate::stdio::Mcp,
    runtime: &Runtime,
    name: &str,
    args: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let result=mcp.handle(runtime,json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args}})).await.context("MCP response missing")?;
    ensure!(
        result.get("error").is_none() && result["result"]["isError"] != true,
        "MCP error {result}"
    );
    Ok(serde_json::from_str(
        result["result"]["content"][0]["text"]
            .as_str()
            .context("tool text missing")?,
    )?)
}
async fn real_mcp(target_optin: bool, checkpoint: bool) -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let relay = Relay::new(
        &root.path().join("relay.db"),
        &url,
        "PUBLIC cooperative cancel test admin",
    )?;
    let credential = |id: &str| Credentials {
        relay_url: url.clone(),
        device_id: id.into(),
        device_token: format!("PUBLIC_COOP_{id}"),
        name: id.into(),
        paired_at: "test".into(),
    };
    let a = credential("source-a");
    let b = credential("target-b");
    for c in [&a, &b] {
        let h = crate::relay::hash(&c.device_token);
        relay.store.put(
            "device",
            &c.device_id,
            &json!({"tokenHash":h,"paused":false}),
            300,
        )?;
        relay
            .store
            .put("device_token", &h, &json!({"deviceId":c.device_id}), 300)?;
    }
    let fleet = Uuid::new_v4();
    let ia = IdentityStore::create(&root.path().join("ia"), wrap(), fleet, &a.device_id)?;
    let ib = IdentityStore::create(&root.path().join("ib"), wrap(), fleet, &b.device_id)?;
    let ka = ia.create_identity()?;
    let kb = ib.create_identity()?;
    let fa = ia.local_fingerprint()?;
    let fb = ib.local_fingerprint()?;
    ia.enroll_peer(
        PeerApproval::verify(fleet, &b.device_id, kb.public(), &fb)?,
        "target",
        1,
    )?;
    ib.enroll_peer(
        PeerApproval::verify(fleet, &a.device_id, ka.public(), &fa)?,
        "source",
        1,
    )?;
    ia.set_peer_endpoint(&b.device_id, EndpointSlot::Primary, &url, &fb)?;
    ib.set_peer_endpoint(&a.device_id, EndpointSlot::Primary, &url, &fa)?;
    let srcdir = root.path().join("source");
    let dstdir = root.path().join("target");
    make_directory(&srcdir)?;
    make_directory(&dstdir)?;
    let src = srcdir.join("input.bin");
    let dst = dstdir.join("output.bin");
    let data = vec![0x5au8; 2 * 1024 * 1024];
    std::fs::write(&src, &data)?;
    let db = dstdir.join("host.db");
    drop(new_private(&db)?);
    let source_db = srcdir.join("tasks.db");
    drop(new_private(&source_db)?);
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let id = Uuid::new_v4();
    let round = json!({"id":id,"role":"source","job":{"version":JOB_VERSION,"fleetId":fleet,"sourceDevice":crate::fleet::protocol::device_digest(&a.device_id)?,"targetDevice":crate::fleet::protocol::device_digest(&b.device_id)?,"transferId":Uuid::new_v4(),"fileId":Uuid::new_v4(),"sourcePath":src,"destinationPath":dst,"bytesTotal":data.len(),"sha256":Sha256::digest(&data).to_vec(),"overwrite":false,"route":"relayOnly","deadlineMs":now+180000,"idempotencyKey":"cooperative-mcp"},"sourceSession":Uuid::new_v4(),"targetSession":Uuid::new_v4(),"chunkBytes":65536,"leaseMs":120000,"issuedAtMs":now-5000,"authorizationId":Uuid::new_v4(),"keyEpoch":Uuid::new_v4()});
    let env_name = format!("FERROC_PUBLIC_COOP_{}", Uuid::new_v4().simple()).to_ascii_uppercase();
    let cfg = |identity: &str,
               device: &str,
               peer: &str,
               pin: String,
               round: serde_json::Value,
               transfer: serde_json::Value| json!({"version":2,"identityStore":root.path().join(identity),"fleet":fleet,"device":device,"protection":{"kind":"suppliedKeyEnv","name":env_name},"peer":{"device":peer,"fingerprint":pin,"slot":"primary","profile":"singleOwner"},"rounds":[round],"dataRoutes":true,"leaseAuthority":{"kind":"singleOwnerSystemClock","uncertaintyMs":100},"transfer":transfer});
    let scfg = root.path().join("source.json");
    std::fs::write(
        &scfg,
        serde_json::to_vec(&cfg(
            "ia",
            &a.device_id,
            &b.device_id,
            fb.hex(),
            round.clone(),
            json!({"windowChunks":4,"mcp":true,"sourceTaskDb":source_db,"cooperativeCancel":true}),
        ))?,
    )?;
    let mut target_round = round.clone();
    target_round["role"] = json!("target");
    let mut target_transfer = json!({"windowChunks":4,"hostDb":db,"linuxAnonymousStage":cfg!(target_os="linux") && !checkpoint,"cooperativeCancel":target_optin});
    if checkpoint {
        target_transfer["retainedCheckpointBytes"] = json!(65536);
    }
    let tcfg = root.path().join("target.json");
    std::fs::write(
        &tcfg,
        serde_json::to_vec(&cfg(
            "ib",
            &b.device_id,
            &a.device_id,
            fa.hex(),
            target_round,
            target_transfer,
        ))?,
    )?;
    unsafe {
        std::env::set_var(
            &env_name,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
    };
    let sp = SetupProvision::load(&scfg, &a.device_id);
    let tp = SetupProvision::load(&tcfg, &b.device_id);
    unsafe { std::env::remove_var(&env_name) };
    let sp = Arc::new(sp?);
    let tp = Arc::new(tp?);
    let grant = sp.rounds()?.into_iter().next().unwrap().2.proposal;
    let routes = root.path().join("routes.json");
    std::fs::write(
        &routes,
        serde_json::to_vec(
            &json!({"version":1,"approvals":[{"sourceDeviceId":a.device_id,"targetDeviceId":b.device_id,"round":round,"profile":"singleOwner","ttlMs":120000}]}),
        )?,
    )?;
    let router = relay.router_with_approved_routes(ApprovedDataRoutes::load(&routes)?);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let sr = Arc::new(Runtime::new(Policy::new(vec![srcdir], false)?));
    let tr = Arc::new(Runtime::new(Policy::new(vec![dstdir], false)?));
    sr.open_fleet_mcp(sp.clone(), 4)?;
    let (stop_s, rx_s) = tokio::sync::watch::channel(false);
    let (stop_t, rx_t) = tokio::sync::watch::channel(false);
    let (connected, mut welcome) = tokio::sync::mpsc::unbounded_channel();
    let tx = connected.clone();
    let rt = tr.clone();
    let target = tokio::spawn(async move {
        transport::run_with_setup_observed_until(
            rt,
            &b,
            &tp,
            false,
            &|event| {
                if event == AgentEvent::Connected {
                    let _ = tx.send("target");
                }
            },
            rx_t,
        )
        .await
    });
    let rt = sr.clone();
    let source = tokio::spawn(async move {
        transport::run_with_setup_observed_until(
            rt,
            &a,
            &sp,
            false,
            &|event| {
                if event == AgentEvent::Connected {
                    let _ = connected.send("source");
                }
            },
            rx_s,
        )
        .await
    });
    let (_guard, hit, release) =
        crate::fleet::relay_io::test_data_gate::hold(grant.job().digest()?);
    let mut release = Some(release);
    let result:anyhow::Result<(Uuid,serde_json::Value)>=async {
        tokio::time::timeout(Duration::from_secs(10),async{let mut ready=std::collections::BTreeSet::new();while ready.len()<2{ready.insert(welcome.recv().await.context("session exited before welcome")?);}Ok::<_,anyhow::Error>(())}).await??;
        let mut mcp=crate::stdio::Mcp::default();mcp.handle(&sr,json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).await.context("initialize")?;
        let started=call(&mut mcp,&sr,"send_file",json!({"roundId":id,"timeoutMs":60000})).await?;let task=Uuid::parse_str(started["taskId"].as_str().context("taskId")?)?;let received=tokio::time::timeout(Duration::from_secs(10),hit).await??;ensure!(received>0,"DATA not reached");let cancel=call(&mut mcp,&sr,"transfer_cancel",json!({"taskId":task})).await?;ensure!(cancel["cancelled"]==true,"cancel not accepted");let _=release.take().unwrap().send(());
        let snapshot=tokio::time::timeout(Duration::from_secs(12),async{loop{let s=call(&mut mcp,&sr,"transfer_get",json!({"taskId":task})).await?;if s["phase"]=="interrupted" || s["phase"]=="failed" || s["phase"]=="peerReportedCompleted"{return Ok::<_,anyhow::Error>(s);}tokio::time::sleep(Duration::from_millis(5)).await;}}).await??;ensure!(snapshot["phase"]=="interrupted" && snapshot["remoteCleanupConfirmed"]==false && snapshot["peerObservation"].is_null(),"falsecompletion {snapshot}");ensure!(snapshot["peerStopObservation"].is_object()==target_optin,"wrongstop {snapshot}");Ok((task,snapshot))
    }.await;
    drop(release);
    let _ = stop_s.send(true);
    let _ = stop_t.send(true);
    let sessions = tokio::join!(
        tokio::time::timeout(Duration::from_secs(10), source),
        tokio::time::timeout(Duration::from_secs(10), target)
    );
    sr.shutdown().await;
    tr.shutdown().await;
    server.abort();
    let _ = server.await;
    let (task, snapshot) = result?;
    sessions.0???;
    sessions.1???;
    let sql =
        rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let body: String = sql.query_row("SELECT body FROM ferroc_fleet_jobs_v1", [], |r| r.get(0))?;
    let row: Snapshot = serde_json::from_str(&body)?;
    ensure!(
        row.receipt().is_none()
            && row.stage().is_some()
            && row.stage().unwrap().reserved_bytes() == data.len() as u64
            && !dst.exists(),
        "targetdebt/receipt"
    );
    ensure!(
        row.phase()
            == if target_optin {
                Phase::CancelRequested
            } else {
                Phase::Transferring
            },
        "targetphase {:?}",
        row.phase()
    );
    if target_optin {
        ensure!(
            snapshot["peerStopObservation"]["bytesReceived"].as_u64() == Some(row.received()),
            "SQLstopcount"
        );
    }
    if checkpoint {
        let cp = row
            .retained_stage()
            .and_then(|s| s.checkpoint())
            .context("MCP checkpoint lost")?;
        ensure!(
            cp.bytes() > 0 && cp.bytes() <= row.received(),
            "MCP checkpoint coverage"
        );
        let stage = row.stage().unwrap();
        ensure!(
            !stage.allocation().unwrap().is_anonymous(),
            "MCP retained stage became anonymous"
        );
        println!(
            "COOPERATIVE_MCP_CHECKPOINT prefix={} received={} schema={}",
            cp.bytes(),
            row.received(),
            sql.query_row("SELECT version FROM ferroc_fleet_meta", [], |r| r
                .get::<_, u32>(0))?
        );
    }
    ensure!(std::fs::read(&src)? == data, "source changed");
    let mcp = sr.fleet_mcp()?.unwrap();
    let history = mcp
        .source_task_journal
        .as_ref()
        .unwrap()
        .get(task)?
        .unwrap();
    ensure!(
        history.peer_observation.is_none() && !history.remote_cleanup_confirmed,
        "sourcehistoryfalsecompletion"
    );
    println!(
        "COOPERATIVE_MCP_SETUP_WS target_optin={target_optin} task_phase={} peer_stop={} target_phase={:?} received={} reserved={} receipt_absent=true target_absent=true",
        snapshot["phase"],
        snapshot["peerStopObservation"].is_object(),
        row.phase(),
        row.received(),
        row.stage().unwrap().reserved_bytes()
    );
    Ok(())
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_configured_cancel_uses_real_setup_owner_and_persists_no_completion_receipt()
-> anyhow::Result<()> {
    Box::pin(real_mcp(true, false)).await
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_peer_without_local_optin_stays_unknown_and_keeps_debt() -> anyhow::Result<()> {
    Box::pin(real_mcp(false, false)).await
}
