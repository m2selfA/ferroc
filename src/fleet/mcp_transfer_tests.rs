use super::*;
#[path = "cooperative_mcp_tests.rs"]
mod cooperative_tests;
use crate::{
    config::Policy,
    fleet::{
        identity::{EndpointSlot, PeerApproval, Protection},
        job::JOB_VERSION,
        setup_config::SetupProvision,
    },
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

#[tokio::test]
async fn history_query_reads_current_runtime_source_journal_without_a_second_fence() {
    use crate::fleet::history_query::{HistoryQueryPeer, HistorySource, HistoryTaskSelector};
    let (root, provision, runtime, round) = fixture();
    let (_, _, local) = provision
        .rounds()
        .unwrap()
        .into_iter()
        .find(|(id, _, _)| *id == round)
        .unwrap();
    let job = local.proposal.job().clone();
    let identity = local.identity.clone();
    let peer = HistoryQueryPeer {
        device: local.peer.device.clone(),
        fingerprint: local.peer.fingerprint.clone(),
        slot: local.peer.slot,
    };
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp.send_file(round, Duration::from_secs(30)).unwrap();
    let before = mcp
        .source_task_journal
        .as_ref()
        .unwrap()
        .get(task)
        .unwrap()
        .unwrap();
    let scope = runtime.open_fleet_history_queries(identity, peer).unwrap();
    let cold = root.path().join("source-task/source-task.db");
    assert!(
        scope
            .approve_source(
                job.clone(),
                HistoryTaskSelector::Task(task),
                HistorySource::Existing(&cold)
            )
            .is_err()
    );
    let approval = scope
        .approve_source(
            job,
            HistoryTaskSelector::Task(task),
            HistorySource::CurrentRuntime,
        )
        .unwrap();
    assert_eq!(approval.source_history_revision(), Some(before.revision));
    let after = mcp
        .source_task_journal
        .as_ref()
        .unwrap()
        .get(task)
        .unwrap()
        .unwrap();
    assert_eq!(before, after);
    assert!(after.peer_observation.is_none());
    assert!(!root.path().join("host.db").exists());
    assert!(!root.path().join("d.bin").exists());
    runtime.shutdown_fleet_host().await.unwrap();
    assert!(approval.begin_source().is_err());
}

fn wrap() -> Protection {
    let hex = b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let mut key = Zeroizing::new([0u8; 32]);
    for (i, byte) in key.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(std::str::from_utf8(&hex[i * 2..i * 2 + 2]).unwrap(), 16).unwrap();
    }
    Protection::supplied_key(key).unwrap()
}

fn fixture() -> (tempfile::TempDir, Arc<SetupProvision>, Arc<Runtime>, Uuid) {
    fixture_with_source_db(None)
}

fn fixture_with_source_db(
    existing_source_db: Option<&std::path::Path>,
) -> (tempfile::TempDir, Arc<SetupProvision>, Arc<Runtime>, Uuid) {
    let root = tempfile::tempdir().unwrap();
    let fleet = Uuid::new_v4();
    let a = crate::fleet::identity::IdentityStore::create(
        &root.path().join("a"),
        wrap(),
        fleet,
        "dev-a",
    )
    .unwrap();
    let b = crate::fleet::identity::IdentityStore::create(
        &root.path().join("b"),
        wrap(),
        fleet,
        "dev-b",
    )
    .unwrap();
    let fb = {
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
        fb
    };
    a.set_peer_endpoint("dev-b", EndpointSlot::Primary, "https://relay.example", &fb)
        .unwrap();
    std::fs::write(root.path().join("s.bin"), b"abc").unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let round = Uuid::new_v4();
    let source_task_db = match existing_source_db {
        Some(path) => path.to_path_buf(),
        None => {
            let source_task_dir = root.path().join("source-task");
            crate::fleet::identity::make_directory(&source_task_dir).unwrap();
            let path = source_task_dir.join("source-task.db");
            drop(crate::fleet::identity::new_private(&path).unwrap());
            path
        }
    };
    let job = json!({"version":JOB_VERSION,"fleetId":fleet,"sourceDevice":crate::fleet::protocol::device_digest("dev-a").unwrap(),"targetDevice":crate::fleet::protocol::device_digest("dev-b").unwrap(),"transferId":Uuid::new_v4(),"fileId":Uuid::new_v4(),"sourcePath":root.path().join("s.bin").to_str().unwrap(),"destinationPath":root.path().join("d.bin").to_str().unwrap(),"bytesTotal":3,"sha256":Sha256::digest(b"abc").to_vec(),"overwrite":false,"route":"relayOnly","deadlineMs":now+900000,"idempotencyKey":"mcp-test"});
    let value = json!({"version":2,"identityStore":root.path().join("a"),"fleet":fleet,"device":"dev-a","protection":{"kind":"suppliedKeyEnv","name":"FERROC_TEST_WRAP"},"peer":{"device":"dev-b","fingerprint":fb.hex(),"slot":"primary","profile":"singleOwner"},"rounds":[{"id":round,"role":"source","job":job,"sourceSession":Uuid::new_v4(),"targetSession":Uuid::new_v4(),"chunkBytes":65536,"leaseMs":120000,"issuedAtMs":now-5000,"authorizationId":Uuid::new_v4(),"keyEpoch":Uuid::new_v4()}],"dataRoutes":true,"leaseAuthority":{"kind":"singleOwnerSystemClock","uncertaintyMs":100},"transfer":{"windowChunks":4,"hostDb":root.path().join("host.db").to_str().unwrap(),"sourceTaskDb":source_task_db,"mcp":true}});
    let path = root.path().join("setup.json");
    std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    unsafe {
        std::env::set_var(
            "FERROC_TEST_WRAP",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
    };
    let provision = Arc::new(SetupProvision::load(&path, "dev-a").unwrap());
    let runtime = Arc::new(Runtime::new(
        Policy::new(vec![root.path().to_path_buf()], false).unwrap(),
    ));
    (root, provision, runtime, round)
}

#[cfg(any(windows, target_os = "linux"))]
fn recovery_fixture() -> (tempfile::TempDir, Arc<SetupProvision>, Arc<Runtime>, Uuid) {
    let (root, old, runtime, round) = fixture();
    let (_, _, approval) = old.rounds().unwrap().into_iter().next().unwrap();
    let grant = approval.proposal;
    let path = root.path().join("setup.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let item = &mut value["rounds"][0];
    item["job"]["transferId"] = json!(Uuid::new_v4());
    item["job"]["fileId"] = json!(Uuid::new_v4());
    item["job"]["idempotencyKey"] = json!("mcp-recovery");
    for key in [
        "sourceSession",
        "targetSession",
        "authorizationId",
        "keyEpoch",
    ] {
        item[key] = json!(Uuid::new_v4());
    }
    item["recovery"] = json!({"oldJob":grant.job(),"checkpoint":{
        "version":1,"bytes":3,"sha256":Sha256::digest(b"abc").to_vec(),
        "job_digest":grant.job().digest().unwrap(),"grant_digest":grant.digest(),
        "binding":grant.grant().binding,"revision":3},"maxPrefixBytes":3});
    std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    let provision = Arc::new(SetupProvision::load(&path, "dev-a").unwrap());
    (root, provision, runtime, round)
}

#[test]
fn tool_definitions_are_exactly_the_four_local_tasks() {
    let names: Vec<_> = tool_definitions().into_iter().map(|t| t.name).collect();
    assert_eq!(
        names,
        vec!["send_file", "sync_dir", "transfer_get", "transfer_cancel"]
    );
}

#[tokio::test]
async fn local_mcp_surface_is_attached_only_after_explicit_registration() {
    let (_root, provision, runtime, round) = fixture();
    let base = runtime.tools_for().unwrap();
    assert!(!base.iter().any(|t| t.name == "send_file"));
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let attached = runtime.tools_for().unwrap();
    assert_eq!(attached.len(), base.len() + 4);
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp.send_file(round, Duration::from_secs(30)).unwrap();
    let snap = mcp.get(task).unwrap();
    assert!(matches!(
        snap.phase,
        super::super::transfer_tasks::TaskPhase::Queued
            | super::super::transfer_tasks::TaskPhase::Running
    ));
    assert!(mcp.cancel(task).unwrap());
    let _ = mcp.get(task).unwrap();
}

#[tokio::test]
async fn source_task_history_is_local_and_not_peer_completion() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp.send_file(round, Duration::from_secs(30)).unwrap();
    let history = mcp
        .source_task_journal
        .as_ref()
        .expect("fixture enables source task history")
        .get(task)
        .unwrap()
        .expect("queued task is persisted before session handoff");
    assert_eq!(history.task_id, task);
    assert_eq!(
        history.phase,
        super::super::transfer_tasks::TaskPhase::Queued
    );
    assert_eq!(
        history.remote_ack_delivery,
        crate::fleet::journal::RemoteAckDelivery::Unknown
    );
    assert!(history.peer_observation.is_none());
    let current = mcp.get(task).unwrap();
    assert!(current.source_history.is_none());
    assert_eq!(
        current.observation_scope,
        TaskObservationScope::CurrentRuntime
    );
    let by_job = mcp
        .get_by_job(history.transfer_id, history.file_id)
        .unwrap();
    assert_eq!(by_job.id, task);
    assert!(by_job.source_history.is_some());
    assert_eq!(
        by_job.observation_scope,
        TaskObservationScope::SourceHistory
    );
    assert!(mcp.cancel(task).unwrap());
}

#[tokio::test]
async fn local_stdio_mcp_reads_source_history_by_stable_job_keys() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp_runtime = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp_runtime
        .send_file(round, Duration::from_secs(30))
        .unwrap();
    let snapshot = mcp_runtime.get(task).unwrap();
    let mut mcp = crate::stdio::Mcp::default();
    mcp
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        )
        .await
        .unwrap();
    let result = mcp
        .handle(
            &runtime,
            json!({
                "jsonrpc":"2.0",
                "id":2,
                "method":"tools/call",
                "params":{
                    "name":"transfer_get",
                    "arguments":{
                        "transferId":snapshot.transfer_id,
                        "fileId":snapshot.file_id
                    }
                }
            }),
        )
        .await
        .unwrap();
    let returned: serde_json::Value =
        serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(returned["id"], task.to_string());
    assert!(returned["sourceHistory"].is_object());
    assert_eq!(returned["observationScope"], "sourceHistory");

    let mixed = mcp
        .handle(
            &runtime,
            json!({
                "jsonrpc":"2.0",
                "id":3,
                "method":"tools/call",
                "params":{
                    "name":"transfer_get",
                    "arguments":{
                        "taskId":task,
                        "transferId":snapshot.transfer_id,
                        "fileId":snapshot.file_id
                    }
                }
            }),
        )
        .await
        .unwrap();
    assert_eq!(mixed["result"]["isError"], true);
    assert!(mcp_runtime.cancel(task).unwrap());
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn stdio_reads_persisted_remote_history_without_observing_live_completion() {
    use crate::fleet::{
        history_query::{HistorySource, HistoryTaskSelector, backend_fixture},
        sync_exec::CancelToken,
    };

    let f = backend_fixture(b"abc");
    let (source, offer) =
        f.a.approve_source(
            f.job.clone(),
            HistoryTaskSelector::Task(f.task),
            HistorySource::Existing(&f.source_db),
        )
        .unwrap()
        .begin_source_with_consumption()
        .unwrap();
    let (target, challenge) =
        f.b.approve_target_history(f.job.clone(), &f.target_db)
            .unwrap()
            .accept_offer_with_consumption(offer)
            .unwrap();
    let (source, confirm) = source.confirm(challenge).unwrap();
    let reply = target
        .confirm(confirm)
        .unwrap()
        .resolve_existing(&CancelToken::new())
        .unwrap();
    let accepted = source.accept(reply.message().unwrap()).unwrap();
    reply
        .verify_consumption(&accepted.consumption_proof().unwrap().unwrap())
        .unwrap();
    let id = Uuid::new_v4();
    let wire_id = accepted.observation().request_id();
    {
        let journal = SourceTaskJournal::open(&f.source_db).unwrap();
        accepted
            .observation()
            .persist_remote_report(&journal, id)
            .unwrap();
    }
    drop(accepted);

    let (_root, provision, runtime, _) = fixture_with_source_db(Some(&f.source_db));
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let db = mcp.source_task_journal.as_ref().unwrap();
    let original_task = db.get(f.task).unwrap().unwrap();
    let paths = [
        &f.source_db,
        &f.target_db,
        std::path::Path::new(&f.job.destination_path),
    ];
    let original_bytes = paths.map(|path| std::fs::read(path).unwrap());

    let mut rpc = crate::stdio::Mcp::default();
    rpc.handle(&runtime, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).await.unwrap();
    let listed = rpc
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .await
        .unwrap();
    let tools = listed["result"]["tools"].as_array().unwrap();
    let get = tools
        .iter()
        .find(|tool| tool["name"] == "transfer_get")
        .unwrap();
    assert_eq!(
        get["inputSchema"]["properties"]["historyRequestId"]["type"],
        "string"
    );
    assert!(
        !tools
            .iter()
            .any(|tool| tool["name"] == "transfer_reconcile")
    );

    let found = call_history_selector(&mut rpc, &runtime, json!({"historyRequestId":id})).await;
    assert_ne!(found["isError"], true);
    let payload: serde_json::Value =
        serde_json::from_str(found["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(payload["observationScope"], "sourceRemoteHistory");
    assert_eq!(payload["requestId"], json!(id));
    assert_eq!(payload["report"]["requestId"], json!(id));
    assert_eq!(payload["report"]["wireRequestId"], json!(wire_id));
    assert_eq!(
        payload["report"]["jobDigest"],
        json!(f.job.digest().unwrap())
    );
    assert_eq!(
        payload["report"]["targetHistory"]["receipt"],
        json!(f.receipt)
    );
    assert_eq!(
        payload["report"]["targetHistory"]["remoteAckDelivery"],
        "unknown"
    );
    assert!(payload.get("phase").is_none() && payload.get("peerObservation").is_none());
    let encoded = payload.to_string();
    assert!(!encoded.contains("sourcePath") && !encoded.contains("destinationPath"));

    for missing in [Uuid::new_v4(), wire_id] {
        let result =
            call_history_selector(&mut rpc, &runtime, json!({"historyRequestId":missing})).await;
        assert_ne!(result["isError"], true);
        let body: serde_json::Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"observationScope":"sourceRemoteHistory","requestId":missing,"report":null})
        );
    }
    for bad in [
        json!({"historyRequestId":Uuid::nil()}),
        json!({"historyRequestId":"malformed"}),
        json!({"historyRequestId":null}),
        json!({"historyRequestId":id,"taskId":f.task}),
        json!({"historyRequestId":id,"transferId":f.job.transfer_id,"fileId":f.job.file_id}),
        json!({"historyRequestId":id,"sourceTaskDb":"not a caller-selected database"}),
    ] {
        assert_eq!(
            call_history_selector(&mut rpc, &runtime, bad).await["isError"],
            true
        );
    }
    assert!(mcp.tasks.snapshots().unwrap().is_empty());
    assert_eq!(db.get(f.task).unwrap(), Some(original_task));
    assert_eq!(
        paths.map(|path| std::fs::read(path).unwrap()),
        original_bytes
    );

    // A corrupt persisted row is an error, not the same as an absent report.
    let conn = rusqlite::Connection::open(&f.source_db).unwrap();
    assert_eq!(
        conn.execute(
            "UPDATE ferroc_source_remote_history_v1 SET body_sha256=zeroblob(32)",
            []
        )
        .unwrap(),
        1
    );
    drop(conn);
    let corrupt = call_history_selector(&mut rpc, &runtime, json!({"historyRequestId":id})).await;
    assert_eq!(corrupt["isError"], true);
    assert!(
        corrupt["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("digest mismatch")
    );
    runtime.shutdown_fleet_host().await.unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn stdio_remote_history_selector_requires_a_configured_source_journal() {
    let (root, _provision, runtime, _) = fixture();
    let mut rpc = crate::stdio::Mcp::default();
    rpc.handle(&runtime, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).await.unwrap();
    let arguments = json!({"historyRequestId":Uuid::new_v4()});
    let unconfigured = call_history_selector(&mut rpc, &runtime, arguments.clone()).await;
    assert_eq!(unconfigured["isError"], true);
    assert!(
        unconfigured["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not enabled locally")
    );

    let path = root.path().join("setup.json");
    let mut config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    config["transfer"]
        .as_object_mut()
        .unwrap()
        .remove("sourceTaskDb");
    std::fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    let provision = Arc::new(SetupProvision::load(&path, "dev-a").unwrap());
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let without_db = call_history_selector(&mut rpc, &runtime, arguments).await;
    assert_eq!(without_db["isError"], true);
    assert!(
        without_db["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("source task database not configured")
    );
    runtime.shutdown_fleet_host().await.unwrap();
}

#[cfg(any(windows, target_os = "linux"))]
async fn call_history_selector(
    rpc: &mut crate::stdio::Mcp,
    runtime: &Runtime,
    arguments: serde_json::Value,
) -> serde_json::Value {
    let reply = rpc.handle(runtime, json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"transfer_get","arguments":arguments}})).await.unwrap();
    reply
        .get("result")
        .expect("expected an MCP tool result")
        .clone()
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn mcp_recovery_queues_one_approved_round_without_consuming_history() {
    let (root, provision, runtime, round) = recovery_fixture();
    let recovery = provision.recovery(round).unwrap().clone();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    assert!(mcp.sync_dir(&[round], Duration::from_secs(30)).is_err());
    assert!(mcp.tasks.snapshots().unwrap().is_empty());
    let journal = mcp.source_task_journal.as_ref().unwrap();
    assert!(
        journal
            .get_recovery(recovery.local_lineage_id(), recovery.generation)
            .unwrap()
            .is_none()
    );
    let mut starts = mcp.take_starts().unwrap();
    let task = mcp.send_file(round, Duration::from_secs(30)).unwrap();
    let start = starts.try_recv().unwrap();
    assert_eq!(start.round, round);
    assert_eq!(start.task, task);
    assert!(mcp.start_allowed(round, task));
    assert_eq!(journal.get(task).unwrap().unwrap().task_id, task);
    assert!(
        journal
            .get_recovery(recovery.local_lineage_id(), recovery.generation)
            .unwrap()
            .is_none()
    );
    assert!(!root.path().join("d.bin").exists());
    assert!(!root.path().join("host.db").exists());
    assert!(mcp.cancel(task).unwrap());
    assert!(
        tokio::time::timeout(Duration::from_secs(5), mcp.wait_current_completion(task))
            .await
            .unwrap()
            .is_err()
    );
    assert!(!mcp.get(task).unwrap().remote_cleanup_confirmed);
    assert!(
        journal
            .get_recovery(recovery.local_lineage_id(), recovery.generation)
            .unwrap()
            .is_none()
    );
    runtime.shutdown().await;
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn spent_recovery_is_refused_before_registering_a_task() {
    let (_root, provision, runtime, round) = recovery_fixture();
    let recovery = provision.recovery(round).unwrap().clone();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let input = recovery
        .source_history_input(&mcp.rounds.source(round).unwrap().proposal)
        .unwrap();
    let journal = mcp.source_task_journal.as_ref().unwrap();
    let before = journal.begin_recovery(&input).unwrap();
    assert!(mcp.send_file(round, Duration::from_secs(30)).is_err());
    assert!(mcp.tasks.snapshots().unwrap().is_empty());
    assert_eq!(
        journal
            .get_recovery(input.lineage_id, input.generation)
            .unwrap()
            .unwrap(),
        before
    );
    runtime.shutdown().await;
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn bound_mcp_recovery_cancel_before_handoff_persists_and_blocks_restart_after_reopen() {
    let (root, old, runtime, round) = fixture();
    let (_, _, approval) = old.rounds().unwrap().into_iter().next().unwrap();
    let grant = approval.proposal;
    let lineage = Uuid::new_v4();
    let path = root.path().join("setup.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let item = &mut value["rounds"][0];
    item["job"]["transferId"] = json!(Uuid::new_v4());
    item["job"]["fileId"] = json!(Uuid::new_v4());
    item["job"]["idempotencyKey"] = json!(format!("resume-op-v1:{}:1", lineage.simple()));
    for key in [
        "sourceSession",
        "targetSession",
        "authorizationId",
        "keyEpoch",
    ] {
        item[key] = json!(Uuid::new_v4());
    }
    item["recovery"] = json!({
        "oldJob": grant.job(),
        "checkpoint": {
            "version": 1, "bytes": 3, "sha256": Sha256::digest(b"abc").to_vec(),
            "job_digest": grant.job().digest().unwrap(), "grant_digest": grant.digest(),
            "binding": grant.grant().binding, "revision": 3
        },
        "maxPrefixBytes": 3,
        "retainJobDeadline": true,
        "lineageId": lineage,
        "generation": 1
    });
    std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    let provision = Arc::new(SetupProvision::load(&path, "dev-a").unwrap());
    let recovery = provision.recovery(round).unwrap().clone();
    let source_db = provision
        .transfer()
        .unwrap()
        .source_task_db()
        .unwrap()
        .to_path_buf();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let input = recovery
        .source_history_input(&mcp.rounds.source(round).unwrap().proposal)
        .unwrap();
    let task = mcp.send_file(round, Duration::from_secs(30)).unwrap();
    // Cancel before any owner handoff or network DATA begins.
    assert!(mcp.cancel(task).unwrap());
    assert!(
        tokio::time::timeout(Duration::from_secs(5), mcp.wait_current_completion(task))
            .await
            .unwrap()
            .is_err()
    );
    let journal = mcp.source_task_journal.as_ref().unwrap();
    let row = journal.get_recovery(lineage, 1).unwrap().unwrap();
    assert_eq!(
        row.phase,
        crate::fleet::source_task_journal::SourceRecoveryPhase::CancelledLocally
    );
    assert_eq!(row.new_job_digest, input.new_job_digest);
    assert!(!mcp.get(task).unwrap().remote_cleanup_confirmed);
    drop(mcp);
    runtime.shutdown().await;
    drop(runtime);
    // Reopening the same source DB in a fresh Runtime still refuses restarting or advancing.
    let reopened = crate::fleet::source_task_journal::SourceTaskJournal::open(&source_db).unwrap();
    assert!(reopened.check_recovery_start(&input).is_err());
    let mut next = input.clone();
    next.generation = 2;
    next.old_job_digest = input.new_job_digest;
    next.old_transfer_id = input.new_transfer_id;
    next.old_file_id = input.new_file_id;
    next.old_idempotency_key = input.new_idempotency_key.clone();
    next.new_transfer_id = Uuid::new_v4();
    next.new_file_id = Uuid::new_v4();
    next.new_job_digest = [88; 32];
    next.new_idempotency_key = format!("resume-op-v1:{}:2", lineage.simple());
    assert!(
        reopened
            .check_recovery_start(&next)
            .unwrap_err()
            .to_string()
            .contains("lineage cancelled locally")
    );
}
struct WorkerDropFlag(Arc<std::sync::atomic::AtomicBool>);
impl Drop for WorkerDropFlag {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[tokio::test]
async fn session_stop_drains_actual_workers_and_closes_new_admission() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let resource = WorkerDropFlag(dropped.clone());
    let task = mcp
        .tasks
        .launch(
            mcp.rounds.source(round).unwrap().proposal.clone(),
            Duration::from_secs(30),
            move |_| async move {
                let _resource = resource;
                std::future::pending::<Result<super::super::source::PeerCommitObservation>>().await
            },
        )
        .unwrap();
    tokio::task::yield_now().await;
    assert_eq!(
        mcp.tasks.get(task).unwrap().phase,
        super::super::transfer_tasks::TaskPhase::Running
    );
    tokio::time::timeout(Duration::from_secs(5), mcp.stop_session())
        .await
        .unwrap()
        .unwrap();
    assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
    let stopped = mcp.get(task).unwrap();
    assert_eq!(
        stopped.phase,
        super::super::transfer_tasks::TaskPhase::Interrupted
    );
    assert!(!stopped.remote_cleanup_confirmed);
    assert!(mcp.wait_current_completion(task).await.is_err());
    assert!(mcp.send_file(round, Duration::from_secs(30)).is_err());
    assert_eq!(mcp.tasks.snapshots().unwrap().len(), 1);
    runtime.shutdown().await;
}

#[test]
fn historical_nonterminal_phase_is_explicitly_scoped_and_preserved() {
    use crate::fleet::{
        journal::RemoteAckDelivery, source_task_journal::SourceTaskHistory,
        transfer_tasks::TaskPhase,
    };
    for phase in [
        TaskPhase::Queued,
        TaskPhase::Running,
        TaskPhase::CancelRequested,
    ] {
        let history = SourceTaskHistory {
            task_id: Uuid::new_v4(),
            transfer_id: Uuid::new_v4(),
            file_id: Uuid::new_v4(),
            job_digest: [7; 32],
            phase,
            planned_bytes: 3,
            encoded_bytes: None,
            peer_reported_coverage_bytes: None,
            peer_reported_committed_bytes: None,
            peer_observation: None,
            failure: None,
            remote_cleanup_confirmed: false,
            remote_ack_delivery: RemoteAckDelivery::Unknown,
            revision: 1,
        };
        let snapshot = McpTransfer::historical_snapshot(history.clone());
        assert_eq!(
            snapshot.observation_scope,
            TaskObservationScope::SourceHistory
        );
        assert_eq!(snapshot.phase, phase);
        assert!(snapshot.peer_observation.is_none());
        assert_eq!(snapshot.source_history, Some(history));
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["observationScope"], "sourceHistory");
        assert_eq!(json["phase"], serde_json::to_value(phase).unwrap());
        assert_eq!(json["sourceHistory"]["remoteAckDelivery"], "unknown");
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
#[ignore = "parent-owned source history process helper; no network or stock CLI"]
async fn source_history_process_child() {
    let root = std::path::PathBuf::from(
        std::env::var_os("FERROC_HISTORY_PROBE_ROOT").expect("parent-owned fixture root"),
    );
    let round = Uuid::parse_str(&std::env::var("FERROC_HISTORY_PROBE_ROUND").unwrap()).unwrap();
    let provision = Arc::new(SetupProvision::load(&root.join("setup.json"), "dev-a").unwrap());
    let runtime = Arc::new(Runtime::new(
        Policy::new(vec![root.clone()], false).unwrap(),
    ));
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp.send_file(round, Duration::from_secs(60)).unwrap();
    let snapshot = mcp.get(task).unwrap();
    let history = mcp
        .source_task_journal
        .as_ref()
        .unwrap()
        .get(task)
        .unwrap()
        .unwrap();
    let result = json!({"pid":std::process::id(),"snapshot":snapshot,"sourceHistory":history});
    let pending = root.join("source-task/history-probe.pending");
    let mut file = crate::fleet::identity::new_private(&pending).unwrap();
    serde_json::to_writer(&mut file, &result).unwrap();
    file.sync_all().unwrap();
    drop(file);
    std::fs::rename(pending, root.join("source-task/history-probe.json")).unwrap();
    std::future::pending::<()>().await;
}

#[cfg(any(windows, target_os = "linux"))]
struct HistoryChild(std::process::Child);
#[cfg(any(windows, target_os = "linux"))]
impl Drop for HistoryChild {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn stopped_source_process_history_is_queryable_without_recreating_tasks() {
    use crate::fleet::{
        journal::RemoteAckDelivery, source_task_journal::SourceTaskHistory,
        transfer_tasks::TaskPhase,
    };
    use std::process::{Command, Stdio};
    let (root, provision, runtime, round) = fixture();
    let ready_path = root.path().join("source-task/history-probe.json");
    let log_path = root.path().join("source-task/history-child.log");
    let log = crate::fleet::identity::new_private(&log_path).unwrap();
    let mut child = HistoryChild(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "fleet::mcp_transfer::tests::source_history_process_child",
                "--ignored",
                "--nocapture",
            ])
            .env("FERROC_HISTORY_PROBE_ROOT", root.path())
            .env("FERROC_HISTORY_PROBE_ROUND", round.to_string())
            .env(
                "FERROC_TEST_WRAP",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            )
            .stdout(Stdio::from(log.try_clone().unwrap()))
            .stderr(Stdio::from(log))
            .spawn()
            .unwrap(),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let ready: serde_json::Value = loop {
        if ready_path.exists() {
            break serde_json::from_slice(&std::fs::read(&ready_path).unwrap()).unwrap();
        }
        if let Some(status) = child.0.try_wait().unwrap() {
            panic!(
                "history helper exited before ready: {status}; {}",
                std::fs::read_to_string(&log_path).unwrap()
            );
        }
        assert!(
            std::time::Instant::now() < deadline,
            "history helper did not become ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_ne!(ready["pid"].as_u64().unwrap(), std::process::id() as u64);
    assert_eq!(ready["snapshot"]["observationScope"], "currentRuntime");
    let recorded: SourceTaskHistory =
        serde_json::from_value(ready["sourceHistory"].clone()).unwrap();
    assert_eq!(recorded.phase, TaskPhase::Queued);
    let database = root.path().join("source-task/source-task.db");
    let busy = SourceTaskJournal::open(&database)
        .err()
        .expect("live helper holds source fence");
    assert!(
        matches!(
            busy.downcast_ref::<std::fs::TryLockError>(),
            Some(std::fs::TryLockError::WouldBlock)
        ),
        "{busy:?}"
    );
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    assert!(child.0.try_wait().unwrap().is_some());

    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    assert!(mcp.tasks.get(recorded.task_id).is_err());
    let mut starts = mcp.take_starts().unwrap();
    let mut rpc = crate::stdio::Mcp::default();
    rpc.handle(&runtime, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).await.unwrap();
    for (index, arguments) in [
        json!({"taskId":recorded.task_id}),
        json!({"transferId":recorded.transfer_id,"fileId":recorded.file_id}),
    ]
    .into_iter()
    .enumerate()
    {
        let reply = rpc.handle(&runtime, json!({"jsonrpc":"2.0","id":index+2,"method":"tools/call","params":{"name":"transfer_get","arguments":arguments}})).await.unwrap();
        assert_ne!(reply["result"]["isError"], true);
        let snapshot: serde_json::Value =
            serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(snapshot["id"], recorded.task_id.to_string());
        assert_eq!(snapshot["observationScope"], "sourceHistory");
        assert_eq!(snapshot["phase"], "queued");
        assert!(snapshot["peerObservation"].is_null());
        assert_eq!(
            snapshot["sourceHistory"],
            serde_json::to_value(&recorded).unwrap()
        );
        assert!(!snapshot["remoteCleanupConfirmed"].as_bool().unwrap());
    }
    assert!(matches!(
        starts.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    assert!(mcp.cancel(recorded.task_id).is_err());
    assert!(mcp.get(Uuid::new_v4()).is_err());
    assert!(mcp.get_by_job(Uuid::new_v4(), recorded.file_id).is_err());
    let after = mcp
        .source_task_journal
        .as_ref()
        .unwrap()
        .get(recorded.task_id)
        .unwrap()
        .unwrap();
    assert_eq!(after, recorded);
    assert_eq!(after.remote_ack_delivery, RemoteAckDelivery::Unknown);
    assert!(!root.path().join("d.bin").exists());
    assert!(!root.path().join("host.db").exists());
    runtime.shutdown().await;
}

#[tokio::test]
async fn explicit_request_selects_only_the_matching_approved_round() {
    let (root, provision, runtime, _round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let request = TransferRequest {
        source_device_id: "dev-a".into(),
        target_device_id: "dev-b".into(),
        source_path: root.path().join("s.bin").to_str().unwrap().into(),
        destination_path: root.path().join("d.bin").to_str().unwrap().into(),
        idempotency_key: "mcp-test".into(),
        timeout_ms: Some(30_000),
    };
    let task = mcp.send_file_request(request.clone()).unwrap();
    assert!(matches!(
        mcp.get(task).unwrap().phase,
        super::super::transfer_tasks::TaskPhase::Queued
            | super::super::transfer_tasks::TaskPhase::Running
    ));
    assert!(mcp.cancel(task).unwrap());

    let mut changed = request.clone();
    changed.destination_path = root.path().join("other.bin").to_str().unwrap().into();
    assert!(
        mcp.send_file_request(changed).is_err(),
        "destination changes cannot select the approved job"
    );
    let mut wrong_peer = request.clone();
    wrong_peer.target_device_id = "dev-c".into();
    assert!(
        mcp.send_file_request(wrong_peer).is_err(),
        "unknown target device cannot select the approved job"
    );
    let mut wrong_key = request;
    wrong_key.idempotency_key = "different".into();
    assert!(
        mcp.send_file_request(wrong_key).is_err(),
        "idempotency changes cannot select the approved job"
    );
}

#[tokio::test]
async fn explicit_request_validation_rejects_before_task_registration() {
    let (root, provision, runtime, _round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let base = || TransferRequest {
        source_device_id: "dev-a".into(),
        target_device_id: "dev-b".into(),
        source_path: root.path().join("s.bin").to_str().unwrap().into(),
        destination_path: root.path().join("d.bin").to_str().unwrap().into(),
        idempotency_key: "mcp-test".into(),
        timeout_ms: Some(30_000),
    };

    let mut same_device = base();
    same_device.target_device_id = "dev-a".into();
    assert!(mcp.send_file_request(same_device).is_err());

    let mut control_path = base();
    control_path.source_path.push(char::from_u32(0).unwrap());
    assert!(mcp.send_file_request(control_path).is_err());

    let mut bad_key = base();
    bad_key.idempotency_key = "mcp/test".into();
    assert!(mcp.send_file_request(bad_key).is_err());

    let mut zero_budget = base();
    zero_budget.timeout_ms = Some(0);
    assert!(mcp.send_file_request(zero_budget).is_err());

    let mut oversized_budget = base();
    oversized_budget.timeout_ms = Some(300_001);
    assert!(mcp.send_file_request(oversized_budget).is_err());

    assert!(mcp.active.lock().unwrap().is_empty());
    assert!(mcp.waiters.lock().unwrap().is_empty());
}

#[tokio::test]
async fn local_stdio_mcp_dispatches_explicit_request_fields() {
    let (root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mut mcp = crate::stdio::Mcp::default();
    mcp
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":6,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        )
        .await
        .unwrap();
    let result = mcp
        .handle(
            &runtime,
            json!({
                "jsonrpc":"2.0",
                "id":7,
                "method":"tools/call",
                "params":{
                    "name":"send_file",
                    "arguments":{
                        "sourceDeviceId":"dev-a",
                        "targetDeviceId":"dev-b",
                        "sourcePath":root.path().join("s.bin"),
                        "destinationPath":root.path().join("d.bin"),
                        "idempotencyKey":"mcp-test"
                    }
                }
            }),
        )
        .await
        .unwrap();
    let text = result["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("taskId"),
        "explicit request returns a local task id"
    );

    let mixed = mcp
        .handle(
            &runtime,
            json!({
                "jsonrpc":"2.0",
                "id":8,
                "method":"tools/call",
                "params":{
                    "name":"send_file",
                    "arguments":{
                        "roundId":round,
                        "sourceDeviceId":"dev-a"
                    }
                }
            }),
        )
        .await
        .unwrap();
    assert_eq!(mixed["result"]["isError"], true);
}

#[tokio::test]
async fn local_stdio_mcp_lists_and_dispatches_the_four_tools() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mut mcp = crate::stdio::Mcp::default();
    let init = mcp
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        )
        .await
        .unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "ferroc");
    let list = mcp
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .await
        .unwrap();
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(names.len(), crate::runtime::tools().len() + 4);
    for name in ["send_file", "sync_dir", "transfer_get", "transfer_cancel"] {
        assert!(names.contains(&name), "missing local tool {name}");
    }
    let sent = mcp
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"send_file","arguments":{"roundId":round}}}),
        )
        .await
        .unwrap();
    let text = sent["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("taskId"), "send_file returns a local task id");
    let cancelled = mcp
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"transfer_cancel","arguments":{"roundId":round}}}),
        )
        .await
        .unwrap();
    let cancelled: serde_json::Value =
        serde_json::from_str(cancelled["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(cancelled["cancelled"], true);
    let task = runtime
        .fleet_mcp()
        .unwrap()
        .unwrap()
        .get(Uuid::nil())
        .is_err();
    assert!(task, "unknown task id is rejected");
    let unknown = mcp
        .handle(
            &runtime,
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"transfer_get","arguments":{"taskId":"00000000-0000-0000-0000-000000000000"}}}),
        )
        .await
        .unwrap();
    assert_eq!(unknown["result"]["isError"], true);
}

#[tokio::test]
async fn unknown_round_and_out_of_range_batch_are_rejected() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    assert!(
        mcp.send_file(Uuid::new_v4(), Duration::from_secs(5))
            .is_err()
    );
    assert!(
        mcp.sync_dir(&[round; 9], Duration::from_secs(5)).is_err(),
        "sync_dir is bounded to eight preapproved rounds"
    );
}

#[tokio::test]
async fn cancel_by_round_withdraws_undelivered_waiter_and_batch_cancel_counts_once() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp.send_file(round, Duration::from_secs(30)).unwrap();
    // The owner was never delivered, so the round-level cancel must withdraw
    // the waiter: a later delivery has to be refused instead of starting DATA.
    assert!(
        mcp.cancel_round(round).unwrap(),
        "queued round is cancellable"
    );
    assert!(
        !mcp.cancel_round(round).unwrap(),
        "repeat request is not new"
    );
    let snap = tokio::time::timeout(Duration::from_secs(2), mcp.tasks.wait(task))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        snap.phase,
        super::super::transfer_tasks::TaskPhase::Interrupted
    );
    assert!(!snap.remote_cleanup_confirmed);
    assert_eq!(mcp.cancel_batch(&[round]).unwrap(), 0);
    assert!(mcp.cancel_round(Uuid::new_v4()).is_err(), "unknown round");
}

async fn batch_fixture(capacity: usize) -> (tempfile::TempDir, Arc<Runtime>, Vec<Uuid>) {
    let (root, _old, runtime, first) = fixture();
    let path = root.path().join("setup.json");
    let mut cfg: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let mut rounds = vec![first];
    for index in 1..3 {
        let mut next = cfg["rounds"][0].clone();
        let id = Uuid::new_v4();
        next["id"] = json!(id);
        next["authorizationId"] = json!(Uuid::new_v4());
        next["keyEpoch"] = json!(Uuid::new_v4());
        next["job"]["fileId"] = json!(Uuid::new_v4());
        next["job"]["idempotencyKey"] = json!(format!("mcp-batch-{index}"));
        next["job"]["destinationPath"] = json!(root.path().join(format!("dst-{index}.bin")));
        cfg["rounds"].as_array_mut().unwrap().push(next);
        rounds.push(id);
    }
    std::fs::write(&path, serde_json::to_vec(&cfg).unwrap()).unwrap();
    let provision = Arc::new(SetupProvision::load(&path, "dev-a").unwrap());
    runtime.open_fleet_mcp(provision, capacity).unwrap();
    (root, runtime, rounds)
}

#[tokio::test]
async fn batch_invalid_later_round_has_no_partial_registration() {
    let (_root, runtime, rounds) = batch_fixture(4).await;
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    assert!(
        mcp.sync_dir(&[rounds[0], Uuid::new_v4()], Duration::from_secs(5))
            .is_err()
    );
    assert!(
        mcp.active.lock().unwrap().is_empty(),
        "invalid request registered earlier jobs"
    );
    assert!(mcp.waiters.lock().unwrap().is_empty());
}

#[tokio::test]
async fn batch_precancel_never_enqueues_setup() {
    let (_root, runtime, rounds) = batch_fixture(4).await;
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let mut starts = mcp.take_starts().unwrap();
    let ids = mcp.sync_dir(&rounds, Duration::from_secs(10)).unwrap();
    assert!(mcp.cancel(ids[0]).unwrap());
    for id in ids {
        tokio::time::timeout(Duration::from_secs(2), mcp.tasks.wait(id))
            .await
            .unwrap()
            .unwrap();
    }
    assert!(
        starts.try_recv().is_err(),
        "cancelled round still enqueued setup"
    );
    assert!(mcp.waiters.lock().unwrap().is_empty());
}

#[tokio::test]
async fn batch_running_cancel_drains_remaining_waiters_without_starts() {
    let (_root, runtime, rounds) = batch_fixture(4).await;
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let mut starts = mcp.take_starts().unwrap();
    let ids = mcp.sync_dir(&rounds, Duration::from_secs(10)).unwrap();
    let first = tokio::time::timeout(Duration::from_secs(2), starts.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.round, rounds[0]);
    assert!(mcp.cancel(ids[0]).unwrap());
    for id in ids {
        let snap = tokio::time::timeout(Duration::from_secs(2), mcp.tasks.wait(id))
            .await
            .unwrap()
            .unwrap();
        assert!(snap.phase.is_terminal());
        assert!(!snap.remote_cleanup_confirmed);
    }
    assert!(starts.try_recv().is_err());
    assert!(mcp.waiters.lock().unwrap().is_empty());
}

#[tokio::test]
async fn cancel_invalid_selector_and_batch_have_no_effects() {
    let (_root, runtime, rounds) = batch_fixture(4).await;
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp.send_file(rounds[0], Duration::from_secs(10)).unwrap();
    let bad = runtime
        .call(
            "transfer_cancel",
            json!({"taskId":task,"roundId":rounds[0]}),
        )
        .await;
    assert_eq!(bad.is_error, Some(true), "ambiguous selector accepted");
    assert!(!mcp.get(task).unwrap().phase.is_terminal());
    assert!(mcp.cancel_batch(&[rounds[0], Uuid::new_v4()]).is_err());
    assert_ne!(
        mcp.get(task).unwrap().phase,
        super::super::transfer_tasks::TaskPhase::CancelRequested
    );
    assert!(mcp.cancel_batch(&[]).is_err());
    assert!(mcp.cancel_batch(&[rounds[0]; 9]).is_err());
    assert!(mcp.cancel_batch(&[rounds[0]; 2]).is_err());
    mcp.cancel(task).unwrap();
}

#[tokio::test]
async fn duplicate_batch_rounds_are_rejected() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    // A repeated round is rejected as a duplicate batch entry rather than
    // silently starting twice.
    assert!(
        mcp.sync_dir(&[round, round], Duration::from_secs(5))
            .is_err()
    );
}

#[tokio::test]
async fn runtime_shutdown_closes_mcp_task_table_and_stale_service() {
    let (_root, provision, runtime, round) = fixture();
    runtime.open_fleet_mcp(provision, 4).unwrap();
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    let task = mcp.send_file(round, Duration::from_secs(30)).unwrap();
    tokio::time::timeout(Duration::from_secs(2), runtime.shutdown())
        .await
        .unwrap();
    assert_eq!(
        mcp.get(task).unwrap().phase,
        super::super::transfer_tasks::TaskPhase::Interrupted,
        "Runtime returned with MCP worker still live"
    );
    assert!(
        runtime.fleet_tasks().unwrap().is_some(),
        "MCP ids were outside Runtime lifecycle"
    );
    assert!(
        mcp.send_file(Uuid::new_v4(), Duration::from_secs(5))
            .is_err()
    );
    let same = runtime.fleet_tasks().unwrap().unwrap().get(task).unwrap();
    assert_eq!(same.phase, mcp.get(task).unwrap().phase);
}

#[tokio::test]
async fn runtime_mcp_cannot_replace_an_existing_task_attachment() {
    let (_root, provision, runtime, _round) = fixture();
    let old = runtime.open_fleet_tasks(2).unwrap();
    assert!(runtime.open_fleet_mcp(provision, 4).is_err());
    assert!(runtime.fleet_mcp().unwrap().is_none());
    old.stop_admission().unwrap();
    assert!(runtime.open_fleet_tasks(4).is_err());
}

#[tokio::test]
async fn oversized_batch_capacity_is_rejected_before_registration() {
    let (_root, runtime, rounds) = batch_fixture(1).await;
    let mcp = runtime.fleet_mcp().unwrap().unwrap();
    assert!(mcp.sync_dir(&rounds, Duration::from_secs(5)).is_err());
    assert!(mcp.active.lock().unwrap().is_empty());
    assert!(mcp.waiters.lock().unwrap().is_empty());
}
