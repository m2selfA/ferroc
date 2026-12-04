use super::*;
use crate::fleet::{
    directory_catalog::{DirectoryCatalog, DraftOptions},
    inventory::InventoryLimits,
    journal::JobKey,
    route_control::ApprovedDataRoutes,
};
use crate::{
    relay::Relay,
    transport::{AgentEvent, Credentials},
};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::{oneshot, watch},
    time::timeout,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a same-source FERROC_TEST_BINARY stock CLI"]
async fn stock_target_confirms_then_receives_two_files_and_drains() -> Result<()> {
    let binary = PathBuf::from(std::env::var_os("FERROC_TEST_BINARY").expect("FERROC_TEST_BINARY"));
    let relay_root = tempfile::tempdir()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let relay = Relay::new(
        &relay_root.path().join("relay.db"),
        &url,
        "PUBLIC DIRECTORY CLI TEST",
    )?;
    let f = F::for_relay(&url);
    let (review, _, _, source, target) = setup_material(&f, 2);
    let now = epoch();
    let catalog = DirectoryCatalog::draft(
        source,
        target,
        review.constraints.clone(),
        DraftOptions {
            fleet_id: f.base.job().fleet_id,
            issued_at_ms: now - 1000,
            deadline_ms: now + 180000,
            idempotency_prefix: "stock-target-test".into(),
            chunk_bytes: 65536,
            clock_uncertainty_ms: 1,
            task_timeout_ms: 30000,
            create_missing_directories: false,
            file_mtime: None,
            directory_mtime: None,
        },
    )?;
    let root = f.root.path();
    let catalog_path = root.join("directory-catalog.json");
    std::fs::write(&catalog_path, catalog.to_bytes()?)?;
    let approval_path = root.join("target-confirmation.json");
    let approval = json!({"version":1,"catalog":catalog_path,"catalogId":catalog.id(),
        "fleetId":catalog.options().fleet_id,"clockUncertaintyMs":1,"allowReplace":false,
        "maxFiles":2,"maxBytes":200000});
    std::fs::write(&approval_path, serde_json::to_vec(&approval)?)?;
    let bad_path = root.join("wrong-confirmation.json");
    let mut bad = approval;
    bad["catalogId"] = json!("wrong");
    std::fs::write(&bad_path, serde_json::to_vec(&bad)?)?;
    let static_path = root.join("b.json");
    let setup_path = root.join("directory-setup.json");
    let mut setup: serde_json::Value = serde_json::from_slice(&std::fs::read(&static_path)?)?;
    setup["rounds"] = json!([]);
    std::fs::write(&setup_path, serde_json::to_vec(&setup)?)?;
    let token = |device: &str| format!("PUBLIC_DIR_TARGET_CLI_{device}");
    let command = |setup: &Path| {
        let mut cmd = Command::new(&binary);
        cmd.args([
            "--allow-dir",
            root.join("work").to_str().unwrap(),
            "agent",
            "--relay",
            &url,
            "--device-id",
            "dev-b",
            "--home",
            root.join("agent-home").to_str().unwrap(),
            "--fleet-setup",
            setup.to_str().unwrap(),
            "--no-proxy",
        ]);
        cmd.env("FERROC_TOKEN", token("dev-b"))
            .env("FERROC_NATIVE_ROUND_TEST_KEY", "11".repeat(32));
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        cmd
    };
    // The listener is not being served yet: each rejection must happen locally.
    for (setup, confirm, no_transfers, expected) in [
        (&setup_path, None, false, "setup config needs 1..=4 rounds"),
        (
            &setup_path,
            Some(&bad_path),
            false,
            "local confirmation differs from reviewed catalog",
        ),
        (
            &static_path,
            Some(&approval_path),
            false,
            "directory target setup must have no static rounds",
        ),
        (
            &setup_path,
            Some(&approval_path),
            true,
            "directory target disabled by --no-transfers",
        ),
    ] {
        let mut cmd = command(setup);
        if let Some(path) = confirm {
            cmd.arg("--fleet-directory-target").arg(path);
        }
        if no_transfers {
            cmd.arg("--no-transfers");
        }
        let output = timeout(Duration::from_secs(10), cmd.output()).await??;
        let err = String::from_utf8(output.stderr)?;
        assert!(!output.status.success() && err.contains(expected), "{err}");
    }
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    for device in ["dev-a", "dev-b"] {
        let hash = crate::relay::hash(&token(device));
        relay.store.put(
            "device",
            device,
            &json!({"tokenHash":hash,"paused":false}),
            600,
        )?;
        relay
            .store
            .put("device_token", &hash, &json!({"deviceId":device}), 600)?;
    }
    let (router, routes) = relay.router_with_local_route_approvals(ApprovedDataRoutes::empty());
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let mut child = command(&setup_path)
        .arg("--fleet-directory-target")
        .arg(&approval_path)
        .spawn()?;
    let pid = child.id().unwrap();
    let (ready, ready_rx) = oneshot::channel();
    let (drained, drained_rx) = oneshot::channel();
    let mut stderr = BufReader::new(child.stderr.take().unwrap()).lines();
    let observer = tokio::spawn(async move {
        let (mut ready, mut drained) = (Some(ready), Some(drained));
        let mut log = Vec::new();
        while let Some(line) = stderr.next_line().await? {
            assert!(log.len() < 512 && line.len() < 8192);
            if line == "fleet directory target connected" {
                let _ = ready.take().unwrap().send(());
            } else if line == "fleet directory target drained locally" {
                let _ = drained.take().unwrap().send(());
            }
            log.push(line);
        }
        Ok::<_, std::io::Error>(log)
    });
    let (stop, stopped) = watch::channel(false);
    let (source_ready, source_ready_rx) = watch::channel(false);
    let creds = Credentials {
        relay_url: url,
        device_id: "dev-a".into(),
        device_token: token("dev-a"),
        name: "dev-a".into(),
        paired_at: "test".into(),
    };
    let src = f.source.clone();
    let cfg = f.a.clone();
    let mut src_session = tokio::spawn(async move {
        Box::pin(crate::transport::run_with_setup_observed_until(
            src,
            &creds,
            &cfg,
            true,
            &move |e| {
                if e == AgentEvent::Connected {
                    let _ = source_ready.send(true);
                }
            },
            stopped,
        ))
        .await
    });
    let result: Result<_> = async {
        timeout(Duration::from_secs(15), ready_rx).await??;
        let mut r = source_ready_rx;
        timeout(Duration::from_secs(15), r.wait_for(|v| *v)).await??;
        let parent = routes.approve_directory(review.id(), catalog.plan(), "dev-a", "dev-b")?;
        let members = [catalog.member(0)?, catalog.member(1)?];
        let source_decision = confirmation(&catalog, "dev-a", 2);
        let mut run = catalog.confirm_source(&f.source, source_decision, &CancelToken::new())?;
        for (i, (id, grant)) in members.iter().enumerate() {
            timeout(Duration::from_secs(10), async {
                while !parent.previous_pair_drained()? {
                    tokio::task::yield_now().await;
                }
                Ok::<_, anyhow::Error>(())
            })
            .await??;
            parent.approve_next(*id, grant.clone(), Duration::from_secs(60))?;
            let status = run.run_next(&CancelToken::new()).await?;
            assert_eq!(status.settled, i + 1, "{:?}", run.ledger().failure());
        }
        timeout(Duration::from_secs(10), drained_rx).await??;
        let observed = run
            .ledger()
            .entries()
            .iter()
            .map(|r| r.receipt().unwrap().clone())
            .collect::<Vec<_>>();
        Ok((members, observed))
    }
    .await;
    // An explicit operator stop is separate from the final source/target receipts.
    assert_eq!(unsafe { libc::kill(pid as libc::pid_t, libc::SIGINT) }, 0);
    let exit = timeout(Duration::from_secs(10), child.wait()).await??;
    let logs = timeout(Duration::from_secs(5), observer).await???;
    let _ = stop.send(true);
    let source_exit = timeout(Duration::from_secs(10), &mut src_session).await;
    routes.stop()?;
    server.abort();
    let _ = server.await;
    source_exit???;
    assert!(exit.success(), "{exit}: {logs:?}");
    let (members, observed) = result?;
    let events = logs
        .iter()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|v| {
            v["event"] == "fleetTransferCompletion" && v["evidence"] == "targetSettledLocally"
        })
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    let host = f
        .target
        .open_fleet_host(&root.join("work/host.db"), InventoryLimits::default())?;
    for ((_, grant), receipt) in members.iter().zip(&observed) {
        let row = host.get(&JobKey::from_job(grant.job()))?.unwrap();
        assert_eq!(row.receipt(), Some(receipt));
        assert!(
            events
                .iter()
                .any(|e| e["jobDigest"] == json!(grant.job().digest().unwrap())
                    && e["receipt"] == json!(receipt))
        );
        assert_eq!(
            std::fs::read(&grant.job().source_path)?,
            std::fs::read(&grant.job().destination_path)?
        );
    }
    assert_eq!(host.inventory()?.recorded_usage(), (0, 0));
    host.close()?;
    f.source.shutdown().await;
    f.target.shutdown().await;
    Ok(())
}
