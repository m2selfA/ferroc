use crate::{
    fleet::{
        history_query::backend_fixture, identity::EndpointSlot,
        source_task_journal::SourceRemoteHistoryReport,
    },
    relay::Relay,
    transport::{self, Credentials},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};
use uuid::Uuid;

#[tokio::test]
async fn explicit_stdio_history_rejects_unpaired_home_and_partial_options() {
    let binary = cli_binary();
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("must-not-be-created");
    let config = root.path().join("missing-config.json");
    let cases = [
        (
            vec!["stdio", "--fleet-setup", config.to_str().unwrap()],
            2,
            "--home",
        ),
        (
            vec!["stdio", "--home", home.to_str().unwrap()],
            2,
            "--fleet-setup",
        ),
        (
            vec![
                "stdio",
                "--fleet-setup",
                config.to_str().unwrap(),
                "--home",
                home.to_str().unwrap(),
            ],
            1,
            "existing paired credentials are required; stdio does not pair",
        ),
    ];
    for (args, code, reason) in cases {
        let output = timeout(
            Duration::from_secs(10),
            Command::new(&binary)
                .args(&args)
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(output.status.code(), Some(code));
        assert!(output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(reason), "{error}");
        assert!(!home.exists(), "stdio must not create or pair a home");
        assert!(!config.exists());
    }
}

fn cli_binary() -> PathBuf {
    std::env::var_os("FERROC_TEST_BINARY")
        .map(PathBuf::from)
        .or_else(|| {
            let mut directory = std::env::current_exe().ok()?;
            for _ in 0..8 {
                directory = directory.parent()?.to_path_buf();
                let name = if cfg!(windows) {
                    "ferroc.exe"
                } else {
                    "ferroc"
                };
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            None
        })
        .expect("Cargo CLI binary path is unavailable")
        .canonicalize()
        .unwrap()
}

async fn rpc(
    input: &mut tokio::process::ChildStdin,
    output: &mut BufReader<tokio::process::ChildStdout>,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    let mut line = serde_json::to_vec(&request).unwrap();
    line.push(b'\n');
    input.write_all(&line).await.unwrap();
    input.flush().await.unwrap();
    let mut response = String::new();
    let count = timeout(Duration::from_secs(10), output.read_line(&mut response))
        .await
        .unwrap()
        .unwrap();
    assert!(count > 0, "stdio MCP closed before replying to {method}");
    serde_json::from_str(&response).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn explicit_stdio_history_mcp_reuses_reconcile_and_drains_on_eof() {
    stdio_history_case(false, false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn explicit_stdio_cancel_and_eof_drain_active_history_query() {
    stdio_history_case(true, false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn explicit_stdio_eof_alone_drains_active_history_without_successor() {
    stdio_history_case(false, true).await;
}

async fn stdio_history_case(cancel: bool, eof: bool) {
    let binary = cli_binary();

    // Existing stdio invocation retains its feature-enabled default catalog.
    let mut stock = Command::new(&binary)
        .arg("stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stock_input = stock.stdin.take().unwrap();
    let mut stock_output = BufReader::new(stock.stdout.take().unwrap());
    let initialized = rpc(
        &mut stock_input,
        &mut stock_output,
        1,
        "initialize",
        json!({"protocolVersion":"2025-06-18"}),
    )
    .await;
    assert!(initialized["result"].is_object());
    let catalog = rpc(
        &mut stock_input,
        &mut stock_output,
        2,
        "tools/list",
        json!({}),
    )
    .await;
    let stock_tools = catalog["result"]["tools"].as_array().unwrap();
    assert_eq!(stock_tools.len(), 25);
    assert!(
        !stock_tools
            .iter()
            .any(|tool| tool["name"] == "transfer_reconcile")
    );
    drop(stock_input);
    drop(stock_output);
    assert!(
        timeout(Duration::from_secs(5), stock.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );

    let fixture = backend_fixture(b"stdio-history");
    let root = fixture._temp.path().to_path_buf();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root.join("stdio-history-relay.db"),
        &url,
        "PUBLIC TEST STDIO HISTORY ADMIN",
    )
    .unwrap();
    super::enroll(&relay, "a");
    super::enroll(&relay, "b");
    fixture
        .ia
        .set_peer_endpoint("b", EndpointSlot::Primary, &url, &fixture.bf)
        .unwrap();
    fixture
        .ib
        .set_peer_endpoint("a", EndpointSlot::Primary, &url, &fixture.af)
        .unwrap();
    let router = relay.clone().router_with_history();
    let relay_server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let round_id = Uuid::new_v4();
    let request_id = Uuid::new_v4();
    let request_ids = [request_id, Uuid::new_v4()];
    let source_session = Uuid::new_v4();
    let target_session = Uuid::new_v4();
    let authorization_id = Uuid::new_v4();
    let key_epoch = Uuid::new_v4();
    let job = serde_json::to_value(&fixture.job).unwrap();
    let home_a = root.join("stdio-home-a");
    let home_b = root.join("stdio-home-b");
    let credentials = |device: &str| Credentials {
        relay_url: url.clone(),
        device_id: device.to_owned(),
        device_token: super::token(device),
        name: "PUBLIC TEST STDIO HISTORY".into(),
        paired_at: "2026-11-25T00:00:00Z".into(),
    };
    transport::save_credentials(&home_a.join("device.json"), &credentials("a"))
        .await
        .unwrap();
    transport::save_credentials(&home_b.join("device.json"), &credentials("b"))
        .await
        .unwrap();

    let write_config = |device: &str,
                        peer: &str,
                        fingerprint: &str,
                        role: &str,
                        database: &Path| {
        let mut value = json!({
            "version":2,
            "identityStore":root.join(format!("identity-{device}")),
            "fleet":fixture.job.fleet_id,
            "device":device,
            "protection":{"kind":"suppliedKeyEnv","name":format!("FERROC_HISTORY_CLI_WRAP_{}",device.to_uppercase())},
            "peer":{"device":peer,"fingerprint":fingerprint,"slot":"primary","profile":"singleOwner"},
            "rounds":[{"id":round_id,"role":role,"job":job.clone(),"sourceSession":source_session,"targetSession":target_session,"chunkBytes":65536,"leaseMs":60000,"issuedAtMs":fixture.job.deadline_ms.saturating_sub(110000),"authorizationId":authorization_id,"keyEpoch":key_epoch}],
            "history":{"mcp":role=="source","roundId":round_id,"requestId":request_id,"consumptionProof":true}
        });
        if role == "source" {
            value["history"]["sourceTaskDb"] = json!(database);
            value["history"]["retry"] = json!({"requestIds":request_ids,"budgetMs":45000});
        } else {
            value["history"]["targetDb"] = json!(database);
        }
        value
    };
    let source_config = root.join("stdio-source.json");
    let target_config = root.join("stdio-target.json");
    fs::write(
        &source_config,
        serde_json::to_vec(&write_config(
            "a",
            "b",
            &fixture.bf.hex(),
            "source",
            &fixture.source_db,
        ))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        &target_config,
        serde_json::to_vec(&write_config(
            "b",
            "a",
            &fixture.af.hex(),
            "target",
            &fixture.target_db,
        ))
        .unwrap(),
    )
    .unwrap();
    let source_before = fs::read(&fixture.source_db).unwrap();
    let target_before = fs::read(&fixture.target_db).unwrap();
    let target_bytes_before = fs::read(&fixture.job.destination_path).unwrap();

    let partial_options = [
        (
            vec!["stdio", "--fleet-setup", "/missing/config.json"],
            2,
            "--home",
        ),
        (vec!["stdio", "--home", "/missing/home"], 2, "--fleet-setup"),
    ];
    for (args, code, diagnostic) in partial_options {
        let output = Command::new(&binary)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(code));
        assert!(String::from_utf8_lossy(&output.stderr).contains(diagnostic));
    }

    // A target history file is a valid HistorySession provision, but cannot
    // install a local source MCP batch. Refuse before any agent authenticates.
    let rejected = timeout(
        Duration::from_secs(10),
        Command::new(&binary)
            .args([
                "stdio",
                "--fleet-setup",
                target_config.to_str().unwrap(),
                "--home",
                home_b.to_str().unwrap(),
            ])
            .env("FERROC_HISTORY_CLI_WRAP_B", "42".repeat(32))
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(rejected.status.code(), Some(1));
    assert!(rejected.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&rejected.stderr)
            .contains("stdio --fleet-setup requires history.mcp enabled")
    );
    assert!(relay.devices.lock().unwrap().is_empty());
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_before);

    let token_b = super::token("b");
    let mut target = super::cli_fixture::ObservedCli::new(
        Command::new(&binary)
            .args([
                "--allow-dir",
                root.to_str().unwrap(),
                "agent",
                "--relay",
                &url,
                "--token",
                &token_b,
                "--device-id",
                "b",
                "--home",
                home_b.to_str().unwrap(),
                "--fleet-setup",
                target_config.to_str().unwrap(),
                "--once",
            ])
            .env("FERROC_HISTORY_CLI_WRAP_B", "42".repeat(32))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap(),
    );
    timeout(
        Duration::from_secs(20),
        super::await_requery_history_target(&relay),
    )
    .await
    .unwrap();

    let mut source = super::cli_fixture::ObservedCli::new(
        Command::new(&binary)
            .args([
                "--no-transfers",
                "stdio",
                "--fleet-setup",
                source_config.to_str().unwrap(),
                "--home",
                home_a.to_str().unwrap(),
            ])
            .env("FERROC_HISTORY_CLI_WRAP_A", "41".repeat(32))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap(),
    );
    let mut input = source.stdin.take().unwrap();
    let mut output = BufReader::new(source.stdout.take().unwrap());
    let initialized = rpc(
        &mut input,
        &mut output,
        1,
        "initialize",
        json!({"protocolVersion":"2025-06-18"}),
    )
    .await;
    assert!(initialized["result"].is_object());
    let catalog = rpc(&mut input, &mut output, 2, "tools/list", json!({})).await;
    let tools = catalog["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 26);
    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "transfer_reconcile")
    );

    println!(
        "STDIO_QUERY_PROCESSES={}",
        json!({"source":source.snapshot("MCP ready before start"),"target":target.snapshot("target negotiated before source start")})
    );
    let get = json!({
        "name":"transfer_reconcile",
        "arguments":{"operation":"get","requestId":request_id}
    });
    let before_get = rpc(&mut input, &mut output, 3, "tools/call", get.clone()).await;
    let ready: Value =
        serde_json::from_str(before_get["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(ready["phase"], "ready");
    assert!(
        !relay.devices.lock().unwrap().contains_key("a"),
        "read-only get must not connect to the relay"
    );
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_before);

    let held_result = if cancel || eof {
        Some(relay.hold_next_history_result_for_test())
    } else {
        None
    };
    let start = rpc(
        &mut input,
        &mut output,
        4,
        "tools/call",
        json!({
            "name":"transfer_reconcile",
            "arguments":{"operation":"start","requestId":request_id}
        }),
    )
    .await;
    assert_ne!(start["result"]["isError"], true, "{start}");
    if cancel || eof {
        timeout(
            Duration::from_secs(10),
            relay.history_result_ready_for_test().notified(),
        )
        .await
        .expect("result did not reach the held relay boundary");
        if cancel {
            let cancelled = rpc(
                &mut input,
                &mut output,
                5,
                "tools/call",
                json!({
                    "name":"transfer_reconcile",
                    "arguments":{"operation":"cancel","requestId":request_id}
                }),
            )
            .await;
            assert_ne!(cancelled["result"]["isError"], true, "{cancelled}");
            let terminal: Value = timeout(Duration::from_secs(15), async {
                loop {
                    let reply = rpc(&mut input, &mut output, 6, "tools/call", get.clone()).await;
                    let state: Value = serde_json::from_str(
                        reply["result"]["content"][0]["text"].as_str().unwrap(),
                    )
                    .unwrap();
                    if state["queryActive"] == false {
                        break state;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(terminal["phase"], "cancelledLocally");
            assert_eq!(terminal["remoteAckDelivery"], "unknown");
            assert_eq!(terminal["reports"], json!([]));
        }
        drop(input);
        drop(output);
        let source_output = timeout(Duration::from_secs(10), source.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert!(
            source_output.status.success(),
            "{}",
            String::from_utf8_lossy(&source_output.stderr)
        );
        held_result.as_ref().unwrap().notify_one();
        relay.disconnect("b");
        let target_output = timeout(Duration::from_secs(15), target.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target_output.status.code(), Some(1));
        let target_error = String::from_utf8_lossy(&target_output.stderr);
        assert!(
            target_error.contains("relay") || target_error.contains("WebSocket"),
            "{target_error}"
        );
        assert!(
            !target_error.contains("target verified source-signed acceptance"),
            "{target_error}"
        );
        let journal =
            crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db)
                .expect("EOF drained the source history fence");
        assert!(
            journal
                .get_remote_history_report(request_id)
                .unwrap()
                .is_none()
        );
        drop(journal);
        super::assert_source_used_ids(&fixture.source_db, &request_ids[..1]);
        assert_eq!(fs::read(&fixture.target_db).unwrap(), target_before);
        assert_eq!(
            fs::read(&fixture.job.destination_path).unwrap(),
            target_bytes_before
        );
        println!(
            "STDIO_QUERY_STOP={}",
            json!({"cancel":cancel,"eof":eof,"requestId":request_id,"occupiedRequestIds":&request_ids[..1],"reports":[],"sourceExit":source_output.status.code(),"targetExit":target_output.status.code(),"sourceFenceReopened":true,"targetUnchanged":true,"remoteAckDelivery":"unknown"})
        );
        relay_server.abort();
        let _ = relay_server.await;
        return;
    }
    let completed: Value = timeout(Duration::from_secs(20), async {
        loop {
            let reply = rpc(&mut input, &mut output, 5, "tools/call", get.clone()).await;
            let state: Value =
                serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            if state["phase"] == "completedLocalQuery" && state["queryActive"] == false {
                break state;
            }
            assert_ne!(state["phase"], "failed", "{state}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let reports: Vec<SourceRemoteHistoryReport> =
        serde_json::from_value(completed["reports"].clone()).unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].request_id, request_id);
    assert_eq!(reports[0].target_history.receipt(), Some(&fixture.receipt));
    assert_eq!(
        reports[0].target_history.remote_ack_delivery(),
        crate::fleet::journal::RemoteAckDelivery::Unknown
    );
    assert_eq!(completed["remoteAckDelivery"], "unknown");
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_bytes_before
    );

    // A completed history session intentionally keeps the authenticated socket
    // alive; close the fixture peer explicitly rather than assuming --once means
    // “exit on query completion”.
    relay.disconnect("b");
    drop(input);
    drop(output);
    let source_output = timeout(Duration::from_secs(10), source.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        source_output.status.success(),
        "{}",
        String::from_utf8_lossy(&source_output.stderr)
    );
    let target_output = timeout(Duration::from_secs(15), target.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(target_output.status.code(), Some(1));
    let target_error = String::from_utf8_lossy(&target_output.stderr);
    assert!(
        target_error.contains("relay") || target_error.contains("WebSocket"),
        "{target_error}"
    );
    assert!(
        target_error.contains("target verified source-signed acceptance"),
        "{target_error}"
    );
    let journal =
        crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db).unwrap();
    assert_eq!(
        journal
            .get_remote_history_report(request_id)
            .unwrap()
            .unwrap()
            .target_history
            .receipt(),
        Some(&fixture.receipt)
    );
    drop(journal);
    println!(
        "STDIO_QUERY_COMPLETE={}",
        json!({"requestId":request_id,"report":&reports[0],"expectedReceipt":fixture.receipt,"sourceExit":source_output.status.code(),"targetExit":target_output.status.code(),"sourceFenceReopened":true,"targetUnchanged":true,"remoteAckDelivery":"unknown"})
    );
    relay_server.abort();
    let _ = relay_server.await;
}
