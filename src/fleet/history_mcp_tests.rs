use super::*;
use crate::fleet::{
    history_query::backend_fixture, identity::EndpointSlot, job::LeaseProfile,
    setup_agent::ConfiguredSetupPeer,
};

macro_rules! attach {
    ($f:expr,$url:expr) => {{
        let f = &$f;
        let url = $url;
        let ids = vec![Uuid::new_v4(), Uuid::new_v4()];
        let first = ids[0];
        f.ia.set_peer_endpoint("b", EndpointSlot::Primary, url, &f.bf)
            .unwrap();
        let p = SetupProvision::history_mcp_fixture(
            f.ia.clone(),
            ConfiguredSetupPeer {
                device: "b".into(),
                fingerprint: f.bf.clone(),
                slot: EndpointSlot::Primary,
                profile: LeaseProfile::SingleOwner,
            },
            f.job.clone(),
            f.source_db.clone(),
            ids,
            45000,
        )
        .unwrap();
        let mut policy = Policy::new(vec![f._temp.path().to_path_buf()], false).unwrap();
        policy.allow_transfers = false;
        let r = Arc::new(Runtime::new(policy));
        r.open_fleet_history_mcp(
            p,
            Arc::new(transport::Credentials {
                relay_url: url.into(),
                device_id: "a".into(),
                device_token: "PUBLIC TEST HISTORY TOKEN".into(),
                name: "public-test-a".into(),
                paired_at: "2026-11-25T00:00:00Z".into(),
            }),
        )
        .unwrap();
        (r, first)
    }};
}
fn args(id: Uuid, op: &str) -> Value {
    json!({"operation":op,"requestId":id})
}
fn value(r: crate::protocol::ToolResult) -> Value {
    assert_ne!(r.is_error, Some(true), "{:?}", r.content);
    serde_json::from_str(r.content[0]["text"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn opt_in_catalog_and_get_are_local_only_and_do_not_change_source_bytes() {
    let f = backend_fixture(b"abc");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (r, id) = attach!(&f, &url);
    let before = std::fs::read(&f.source_db).unwrap();
    let names = r
        .tools_for()
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 26);
    assert!(names.contains(&"transfer_reconcile".into()));
    assert!(!names.contains(&"send_file".into()));
    let v = value(r.call("transfer_reconcile", args(id, "get")).await);
    assert_eq!(v["phase"], "ready");
    assert_eq!(v["reports"], json!([]));
    assert_eq!(std::fs::read(&f.source_db).unwrap(), before);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(30), listener.accept())
            .await
            .is_err()
    );
    assert!(
        r.call("transfer_reconcile", args(Uuid::new_v4(), "start"))
            .await
            .is_error
            == Some(true)
    );
    assert!(
        r.call(
            "transfer_reconcile",
            json!({"requestId":id,"operation":"get","targetDb":"x"})
        )
        .await
        .is_error
            == Some(true)
    );
    r.shutdown().await;
}
#[tokio::test(flavor = "current_thread")]
async fn pre_poll_cancel_never_connects_and_duplicate_start_cannot_revive() {
    let f = backend_fixture(b"abc");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (r, id) = attach!(&f, &url);
    let m = r.fleet_history_mcp().unwrap().unwrap();
    m.start().unwrap();
    m.start().unwrap();
    m.cancel().unwrap();
    m.drain().await.unwrap();
    let v = value(r.call("transfer_reconcile", args(id, "start")).await);
    assert_eq!(v["phase"], "cancelledLocally");
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(30), listener.accept())
            .await
            .is_err()
    );
    r.shutdown().await;
    assert!(
        r.call("transfer_reconcile", args(id, "start"))
            .await
            .is_error
            == Some(true)
    );
}
#[tokio::test]
async fn runtime_stop_drains_pending_connection_for_multiple_observers() {
    let f = backend_fixture(b"abc");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (r, id) = attach!(&f, &url);
    value(r.call("transfer_reconcile", args(id, "start")).await);
    let (stream, _) = tokio::time::timeout(std::time::Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let a = r.clone();
    let b = r.clone();
    let (a, b) = tokio::time::timeout(std::time::Duration::from_secs(5), async move {
        tokio::join!(a.shutdown_fleet_host(), b.shutdown_fleet_host())
    })
    .await
    .unwrap();
    a.unwrap();
    b.unwrap();
    drop(stream);
    let v = value(r.call("transfer_reconcile", args(id, "get")).await);
    assert!(!v["queryActive"].as_bool().unwrap());
    assert_eq!(v["phase"], "cancelledLocally");
    assert!(
        r.call("transfer_reconcile", args(id, "start"))
            .await
            .is_error
            == Some(true)
    );
}
#[tokio::test]
async fn disabled_runtime_has_default25_and_does_not_expose_operation() {
    let t = tempfile::tempdir().unwrap();
    let r = Runtime::new(Policy::new(vec![t.path().to_path_buf()], false).unwrap());
    assert_eq!(r.tools_for().unwrap().len(), 25);
    assert!(
        r.call("transfer_reconcile", args(Uuid::new_v4(), "get"))
            .await
            .is_error
            == Some(true)
    );
    r.shutdown().await;
}

#[tokio::test]
async fn stop_between_native_completion_and_drain_signal_keeps_history_phase() {
    let f = backend_fixture(b"abc");
    let (r, _) = attach!(&f, "http://127.0.0.1:9");
    let m = r.fleet_history_mcp().unwrap().unwrap();
    {
        let mut s = m.state.lock().unwrap();
        s.phase = Phase::CompletedLocalQuery;
        s.active = true;
    }
    m.stop_admission().unwrap();
    drop(Exit {
        state: m.state.clone(),
        changed: m.changed.clone(),
    });
    assert_eq!(
        serde_json::to_value(m.state.lock().unwrap().phase).unwrap(),
        "completedLocalQuery"
    );
    assert!(!m.state.lock().unwrap().active);
    r.shutdown().await;
}
