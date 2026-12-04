use super::*;
#[cfg(feature = "fleet-quic")]
#[path = "candidate_relay_tests.rs"]
mod candidate_relay_tests;
#[cfg(feature = "fleet-quic")]
#[path = "fallback_route_relay_tests.rs"]
mod fallback_route_relay_tests;
#[path = "history_stdio_tests.rs"]
mod history_stdio_tests;
#[cfg(feature = "fleet-quic")]
#[path = "stock_candidate_relay_tests.rs"]
mod stock_candidate_relay_tests;
#[tokio::test]
async fn signed_setup_crosses_real_ws_then_local_leased_aead_roundtrip() {
    signed_setup_round(false).await;
}

#[cfg(feature = "fleet-quic")]
#[tokio::test]
async fn live_signed_candidates_cross_the_existing_setup_relay() {
    signed_setup_round(true).await;
}

async fn signed_setup_round(candidates: bool) {
    use crate::{
        config::Policy,
        fleet::{
            auth::PeerRecord,
            identity::{EndpointSlot, IdentityStore, PeerApproval, Protection},
            issuance::{ProposalOptions, propose},
            job::{JOB_VERSION, JobSpec, LeaseProfile, RoutePolicy},
            lease::{ClockSample, TrustedTimeAnchor},
            protocol::device_digest,
            setup::{SetupConfirmation, SetupOffer, SetupPeer, SetupResponse},
        },
        runtime::Runtime,
    };
    use rand_core::{OsRng, RngCore};
    use sha2::{Digest, Sha256};
    use zeroize::Zeroizing;
    let (root, url, relay, broker, server) = start_server(true).await;
    #[cfg(not(feature = "fleet-quic"))]
    let _ = &broker;
    let fleet = Uuid::new_v4();
    let wrap = || {
        let mut key = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(key.as_mut());
        Protection::supplied_key(key).unwrap()
    };
    let a = IdentityStore::create(&root.path().join("id-a"), wrap(), fleet, A).unwrap();
    let b = IdentityStore::create(&root.path().join("id-b"), wrap(), fleet, B).unwrap();
    let (af, bf) = {
        let ka = a.create_identity().unwrap();
        let kb = b.create_identity().unwrap();
        let af = a.local_fingerprint().unwrap();
        let bf = b.local_fingerprint().unwrap();
        a.enroll_peer(
            PeerApproval::verify(fleet, B, kb.public(), &bf).unwrap(),
            "peer-b",
            1,
        )
        .unwrap();
        b.enroll_peer(
            PeerApproval::verify(fleet, A, ka.public(), &af).unwrap(),
            "peer-a",
            1,
        )
        .unwrap();
        (af, bf)
    };
    a.set_peer_endpoint(B, EndpointSlot::Primary, &url, &bf)
        .unwrap();
    b.set_peer_endpoint(A, EndpointSlot::Primary, &url, &af)
        .unwrap();
    std::fs::create_dir(root.path().join("work-a")).unwrap();
    std::fs::create_dir(root.path().join("work-b")).unwrap();
    let source = root.path().join("work-a/input.bin");
    std::fs::write(&source, b"abc").unwrap();
    let target = root.path().join("work-b/output.bin");
    let ra = Arc::new(Runtime::new(
        Policy::new(vec![root.path().join("work-a")], false).unwrap(),
    ));
    let rb = Arc::new(Runtime::new(
        Policy::new(vec![root.path().join("work-b")], false).unwrap(),
    ));
    let job = JobSpec {
        version: JOB_VERSION,
        fleet_id: fleet,
        source_device: device_digest(A).unwrap(),
        target_device: device_digest(B).unwrap(),
        transfer_id: Uuid::new_v4(),
        file_id: Uuid::new_v4(),
        source_path: source.to_str().unwrap().into(),
        destination_path: target.to_str().unwrap().into(),
        bytes_total: 3,
        sha256: Sha256::digest(b"abc").into(),
        overwrite: false,
        pre_image_sha256: None,
        route: if candidates {
            RoutePolicy::DirectPreferred
        } else {
            RoutePolicy::RelayOnly
        },
        deadline_ms: 60_100,
        idempotency_key: "real-ws-signed-setup".into(),
    };
    // PUBLIC synthetic authority decision, not an operational trusted clock.
    let proposal = propose(
        job,
        ProposalOptions {
            source_session: Uuid::new_v4(),
            target_session: Uuid::new_v4(),
            profile: LeaseProfile::SingleOwner,
            issued_at_ms: 100,
            lease_ms: 60_000,
            chunk_bytes: 65536,
        },
    )
    .unwrap();
    let peer_a = SetupPeer {
        device: B,
        expected_fingerprint: &bf,
        endpoint_slot: EndpointSlot::Primary,
        profile: LeaseProfile::SingleOwner,
    };
    let peer_b = SetupPeer {
        device: A,
        expected_fingerprint: &af,
        endpoint_slot: EndpointSlot::Primary,
        profile: LeaseProfile::SingleOwner,
    };
    let mut ws_a = setup_socket(&url, A, candidates).await;
    let mut ws_b = setup_socket(&url, B, candidates).await;
    let (pending_a, offer) = ra.begin_fleet_setup(&a, &proposal, peer_a, 200).unwrap();
    let id = Uuid::new_v4();
    send(&mut ws_a,json!({"stage":"offer","id":id,"peerDevice":B,"payload":String::from_utf8(offer.encode().unwrap()).unwrap()})).await;
    let v = receive(&mut ws_b).await.unwrap();
    assert_eq!(v["fromDevice"], A);
    assert_eq!(v["id"], id.to_string());
    let (pending_b, response) = rb
        .accept_fleet_setup(
            &b,
            &proposal,
            peer_b,
            SetupOffer::decode(v["payload"].as_str().unwrap().as_bytes()).unwrap(),
            200,
        )
        .unwrap();
    send(&mut ws_b,json!({"stage":"response","id":id,"payload":String::from_utf8(response.encode().unwrap()).unwrap()})).await;
    let v = receive(&mut ws_a).await.unwrap();
    assert_eq!(v["fromDevice"], B);
    let (ready_a, confirmation) = pending_a
        .confirm(
            SetupResponse::decode(v["payload"].as_str().unwrap().as_bytes()).unwrap(),
            200,
        )
        .unwrap();
    send(&mut ws_a,json!({"stage":"confirmation","id":id,"payload":String::from_utf8(confirmation.encode().unwrap()).unwrap()})).await;
    let v = receive(&mut ws_b).await.unwrap();
    assert_eq!(v["fromDevice"], A);
    let ready_b = pending_b
        .finish(
            SetupConfirmation::decode(v["payload"].as_str().unwrap().as_bytes()).unwrap(),
            200,
        )
        .unwrap();
    let anchor = || TrustedTimeAnchor::approved_window(ClockSample::now(), 200, 201).unwrap();
    let received = if candidates {
        #[cfg(not(feature = "fleet-quic"))]
        unreachable!("candidate fixture is feature gated");
        #[cfg(feature = "fleet-quic")]
        {
            use crate::fleet::{
                protocol::Direction,
                setup_agent::{ConfiguredSetupPeer, LocalSetupApproval},
            };
            let approval = |identity, device: &str, fingerprint| LocalSetupApproval {
                identity: Arc::new(identity),
                proposal: proposal.clone(),
                peer: ConfiguredSetupPeer {
                    device: device.into(),
                    fingerprint,
                    slot: EndpointSlot::Primary,
                    profile: LeaseProfile::SingleOwner,
                },
                now: Arc::new(|| Ok(200)),
            };
            let a = ra
                .authenticate_fleet_setup(
                    ready_a,
                    approval(a, B, bf),
                    Direction::SourceToTarget,
                    anchor(),
                )
                .unwrap();
            let b = rb
                .authenticate_fleet_setup(
                    ready_b,
                    approval(b, A, af),
                    Direction::TargetToSource,
                    anchor(),
                )
                .unwrap();
            let (mut a, mut b) =
                candidate_relay_tests::exchange_live(id, a, b, &mut ws_a, &mut ws_b).await;
            assert!(!a.test_route_ticket_held() && !b.test_route_ticket_held());
            timeout(Duration::from_secs(1), async {
                while broker.counts().0 != 0 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert_eq!(broker.counts(), (0, 1));
            b.open_record(&a.seal_data(0, b"abc").unwrap()).unwrap()
        }
    } else {
        let mut a = ready_a.authenticate(anchor()).unwrap();
        let mut b = ready_b.authenticate(anchor()).unwrap();
        b.open_record(&a.seal_data(0, b"abc").unwrap()).unwrap()
    };
    // LOCAL record readback only: DATA is NOT sent over the control socket.
    match received {
        PeerRecord::Data { bytes, .. } => assert_eq!(&bytes[..], b"abc"),
        _ => panic!("expected local DATA readback"),
    }
    assert!(!target.exists());
    assert_eq!(
        std::fs::read_dir(root.path().join("work-b"))
            .unwrap()
            .count(),
        0
    );
    drop(ws_a);
    drop(ws_b);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}

use crate::{
    fleet::{
        relay_channel::FleetRelay,
        setup_broker::tests::{public_confirmation, public_offer, public_response},
    },
    network::Network,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    sync::mpsc,
    time::{Duration, timeout},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::WebSocketConfig},
};
type Client = WebSocketStream<reqwest::Upgraded>;
async fn data_control_socket(url: &str, id: &str) -> Client {
    let mut ws = Network::direct()
        .websocket(
            crate::transport::websocket_url(url).unwrap(),
            &token(id),
            WebSocketConfig::default(),
        )
        .await
        .unwrap()
        .unwrap();
    ws.send(Message::Text(json!({"type":"hello","protocol":1,"device":{"deviceId":id},"tools":[],"fleetSetupProtocol":1,"fleetDataProtocol":1}).to_string().into())).await.unwrap();
    ws
}
async fn route_server() -> (
    tempfile::TempDir,
    String,
    Arc<Relay>,
    crate::fleet::job::ValidatedGrant,
    Uuid,
    tokio::task::JoinHandle<()>,
) {
    use crate::fleet::{
        job::{FileGrant, JobSpec, LeaseProfile},
        route_control::ApprovedDataRoutes,
    };
    let root = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root.path().join("relay.db"),
        &url,
        "PUBLIC TEST ROUTE PASSWORD",
    )
    .unwrap();
    for id in [A, B, "third"] {
        enroll(&relay, id);
    }
    // This tests routing-only/token/ticket semantics with INVALID signatures,
    // not local E2E authentication or file permission. Real signing is separate.
    let v: Value = serde_json::from_str(&public_offer(A, B, 900)).unwrap();
    let job: JobSpec = serde_json::from_value(v["job"].clone()).unwrap();
    let grant: FileGrant = serde_json::from_value(v["grant"].clone()).unwrap();
    let g = grant
        .validate_for_profile(job, LeaseProfile::SingleOwner)
        .unwrap();
    let b = &g.grant().binding;
    let id = Uuid::new_v4();
    let round = json!({"id":id,"role":"source","job":g.job(),"sourceSession":b.source_session,"targetSession":b.target_session,"authorizationId":b.authorization_id,"keyEpoch":b.key_epoch,"chunkBytes":g.grant().chunk_bytes,"issuedAtMs":g.grant().issued_at_ms,"leaseMs":g.grant().expires_at_ms-g.grant().issued_at_ms});
    let p = root.path().join("local-routes.json");
    std::fs::write(&p,serde_json::to_vec(&json!({"version":1,"approvals":[{"sourceDeviceId":A,"targetDeviceId":B,"round":round,"profile":"singleOwner","ttlMs":10000}]})).unwrap()).unwrap();
    let router = relay
        .clone()
        .router_with_approved_routes(ApprovedDataRoutes::load(&p).unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (root, url, relay, g, id, server)
}
#[tokio::test]
async fn native_local_route_approval_after_mount_keeps_two_role_ticket_gate() {
    use crate::fleet::{
        job::{FileGrant, JobSpec, LeaseProfile},
        protocol::Direction,
        relay_io::FleetLink,
        route_control::ApprovedDataRoutes,
    };
    let root = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root.path().join("relay.db"),
        &url,
        "PUBLIC LOCAL APPROVAL PASSWORD",
    )
    .unwrap();
    for device in [A, B] {
        enroll(&relay, device);
    }
    // Routing-only PUBLIC invalid-signature fixture; no file or lease evidence.
    let public: Value = serde_json::from_str(&public_offer(A, B, 901)).unwrap();
    let job: JobSpec = serde_json::from_value(public["job"].clone()).unwrap();
    let grant: FileGrant = serde_json::from_value(public["grant"].clone()).unwrap();
    let g = grant
        .validate_for_profile(job, LeaseProfile::SingleOwner)
        .unwrap();
    let id = Uuid::new_v4();
    let (router, local) = relay
        .clone()
        .router_with_local_route_approvals(ApprovedDataRoutes::empty());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let request = json!({"type":"fleetRoute","id":id,"grantDigest":g.digest()});
    let mut denied = data_control_socket(&url, A).await;
    assert_eq!(receive(&mut denied).await.unwrap()["fleetDataProtocol"], 1);
    denied
        .send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    assert_eq!(
        receive(&mut denied).await.unwrap()["code"],
        "FLEET_DATA_REJECTED"
    );
    assert!(receive(&mut denied).await.is_none());
    drop(denied);
    let mut a = data_control_socket(&url, A).await;
    let mut b = data_control_socket(&url, B).await;
    for ws in [&mut a, &mut b] {
        assert_eq!(receive(ws).await.unwrap()["fleetDataProtocol"], 1);
    }
    // LOCAL approval happens after both current authenticated sockets exist.
    local
        .approve_fresh(id, A, B, g.clone(), Duration::from_secs(10))
        .unwrap();
    a.send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    let observation_end = tokio::time::Instant::now() + Duration::from_millis(30);
    let mut heartbeat_frames = 0;
    loop {
        match tokio::time::timeout_at(observation_end, a.next()).await {
            Err(_) => break,
            Ok(Some(Ok(Message::Text(raw)))) => {
                let v: Value = serde_json::from_str(&raw).unwrap();
                assert_eq!(
                    v["type"], "ping",
                    "single presenter received an application frame"
                );
                assert!(v.get("ticket").is_none());
                a.send(Message::Text(
                    json!({"type":"pong","ts":v["ts"]}).to_string().into(),
                ))
                .await
                .unwrap();
                heartbeat_frames += 1;
            }
            Ok(Some(Ok(Message::Ping(p)))) => {
                a.send(Message::Pong(p)).await.unwrap();
            }
            Ok(Some(Ok(Message::Pong(_)))) => {}
            _ => panic!("single presenter socket closed/failed before the ticket gate"),
        }
    }
    eprintln!("LOCAL_ROUTE_SINGLE_PRESENTER_HEARTBEATS={heartbeat_frames}");
    b.send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    let sa = receive(&mut a).await.unwrap();
    let sb = receive(&mut b).await.unwrap();
    assert_eq!(sa["type"], "fleetRoute");
    assert_eq!(sa["grantDigest"], json!(g.digest()));
    assert_eq!(sb["grantDigest"], json!(g.digest()));
    let ta = zeroize::Zeroizing::new(sa["ticket"].as_str().unwrap().to_owned());
    let tb = zeroize::Zeroizing::new(sb["ticket"].as_str().unwrap().to_owned());
    assert_ne!(ta.as_str(), tb.as_str());
    let la = FleetLink::connect(
        &Network::direct(),
        &url,
        &token(A),
        &ta,
        &g,
        Direction::SourceToTarget,
        Duration::from_secs(2),
    )
    .await
    .unwrap();
    let lb = FleetLink::connect(
        &Network::direct(),
        &url,
        &token(B),
        &tb,
        &g,
        Direction::TargetToSource,
        Duration::from_secs(2),
    )
    .await
    .unwrap();
    // Mint a second pair but leave its tickets UNUSED. Rejection after stop
    // must not be explained merely by replay of the already-consumed first pair.
    let public: Value = serde_json::from_str(&public_offer(A, B, 902)).unwrap();
    let job: JobSpec = serde_json::from_value(public["job"].clone()).unwrap();
    let grant: FileGrant = serde_json::from_value(public["grant"].clone()).unwrap();
    let next = grant
        .validate_for_profile(job, LeaseProfile::SingleOwner)
        .unwrap();
    let next_id = Uuid::new_v4();
    local
        .approve_fresh(next_id, A, B, next.clone(), Duration::from_secs(10))
        .unwrap();
    let request = json!({"type":"fleetRoute","id":next_id,"grantDigest":next.digest()});
    a.send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    b.send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    let sa = receive(&mut a).await.unwrap();
    let sb = receive(&mut b).await.unwrap();
    assert_eq!(sa["grantDigest"], json!(next.digest()));
    assert_eq!(sb["grantDigest"], json!(next.digest()));
    let unspent = zeroize::Zeroizing::new(sa["ticket"].as_str().unwrap().to_owned());
    assert!(local.stop().unwrap());
    assert!(!local.stop().unwrap());
    assert!(
        local
            .approve_fresh(Uuid::new_v4(), A, B, next.clone(), Duration::from_secs(10))
            .unwrap_err()
            .to_string()
            .contains("scope stopped")
    );
    assert!(
        FleetLink::connect(
            &Network::direct(),
            &url,
            &token(A),
            &unspent,
            &next,
            Direction::SourceToTarget,
            Duration::from_secs(2)
        )
        .await
        .is_err()
    );
    drop(la);
    drop(lb);
    drop(a);
    drop(b);
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn native_data_route_two_authenticated_presenters_and_single_use_device_bound_tickets() {
    use crate::fleet::{protocol::Direction, relay_io::FleetLink};
    let (root, url, relay, g, id, server) = route_server().await;
    let mut a = data_control_socket(&url, A).await;
    let mut b = data_control_socket(&url, B).await;
    let mut third = data_control_socket(&url, "third").await;
    for ws in [&mut a, &mut b, &mut third] {
        let v = receive(ws).await.unwrap();
        assert_eq!(v["fleetDataProtocol"], 1);
    }
    let request = json!({"type":"fleetRoute","id":id,"grantDigest":g.digest()});
    a.send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    third
        .send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    assert_eq!(
        receive(&mut third).await.unwrap()["code"],
        "FLEET_DATA_REJECTED"
    );
    assert!(receive(&mut third).await.is_none());
    b.send(Message::Text(request.to_string().into()))
        .await
        .unwrap();
    let sa = receive(&mut a).await.unwrap();
    let sb = receive(&mut b).await.unwrap();
    assert_eq!(sa["type"], "fleetRoute");
    assert_eq!(sb["grantDigest"], json!(g.digest()));
    let ta = zeroize::Zeroizing::new(sa["ticket"].as_str().unwrap().to_owned());
    let tb = zeroize::Zeroizing::new(sb["ticket"].as_str().unwrap().to_owned());
    assert!(
        FleetLink::connect(
            &Network::direct(),
            &url,
            &token(B),
            &ta,
            &g,
            Direction::SourceToTarget,
            Duration::from_secs(2)
        )
        .await
        .is_err()
    );
    let la = FleetLink::connect(
        &Network::direct(),
        &url,
        &token(A),
        &ta,
        &g,
        Direction::SourceToTarget,
        Duration::from_secs(2),
    )
    .await
    .unwrap();
    let lb = FleetLink::connect(
        &Network::direct(),
        &url,
        &token(B),
        &tb,
        &g,
        Direction::TargetToSource,
        Duration::from_secs(2),
    )
    .await
    .unwrap();
    assert!(
        FleetLink::connect(
            &Network::direct(),
            &url,
            &token(A),
            &ta,
            &g,
            Direction::SourceToTarget,
            Duration::from_secs(2)
        )
        .await
        .is_err()
    );
    // Control disconnect retires the route even when a DATA socket still lives.
    drop(a);
    offline_device(&relay, A).await;
    assert!(
        FleetLink::connect(
            &Network::direct(),
            &url,
            &token(B),
            &tb,
            &g,
            Direction::TargetToSource,
            Duration::from_secs(2)
        )
        .await
        .is_err()
    );
    drop(la);
    drop(lb);
    drop(b);
    drop(third);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}
#[tokio::test]
async fn native_control_disconnect_invalidates_an_unclaimed_data_ticket() {
    use crate::fleet::{protocol::Direction, relay_io::FleetLink};
    let (root, url, relay, g, id, server) = route_server().await;
    let mut a = data_control_socket(&url, A).await;
    let mut b = data_control_socket(&url, B).await;
    receive(&mut a).await.unwrap();
    receive(&mut b).await.unwrap();
    let request = json!({"type":"fleetRoute","id":id,"grantDigest":g.digest()}).to_string();
    a.send(Message::Text(request.clone().into())).await.unwrap();
    b.send(Message::Text(request.into())).await.unwrap();
    let sa = receive(&mut a).await.unwrap();
    let sb = receive(&mut b).await.unwrap();
    let ta = zeroize::Zeroizing::new(sa["ticket"].as_str().unwrap().to_owned());
    let tb = zeroize::Zeroizing::new(sb["ticket"].as_str().unwrap().to_owned());
    let mut endpoint = crate::transport::websocket_url(&url).unwrap();
    endpoint.set_path("/fleet/ws");
    let mut data = Network::direct()
        .fleet_websocket(endpoint, &token(A), &ta, WebSocketConfig::default())
        .await
        .unwrap()
        .unwrap();
    // B has NOT claimed yet. Observe the actual waiting A socket close, not a
    // spent-ticket error that would pass even if disconnect forgot the route.
    drop(a);
    let closed = timeout(Duration::from_secs(5), data.next()).await.unwrap();
    assert!(matches!(
        closed,
        None | Some(Err(_)) | Some(Ok(Message::Close(_)))
    ));
    assert!(
        FleetLink::connect(
            &Network::direct(),
            &url,
            &token(B),
            &tb,
            &g,
            Direction::TargetToSource,
            Duration::from_secs(2)
        )
        .await
        .is_err()
    );
    drop(data);
    drop(b);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}
async fn offline_device(r: &Relay, id: &str) {
    timeout(Duration::from_secs(5), async {
        while r.devices.lock().unwrap().contains_key(id) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn native_data_negotiation_requires_independent_approval_router() {
    let (root, url, relay, _broker, server) = start_server(true).await;
    let mut a = data_control_socket(&url, A).await;
    assert_eq!(
        receive(&mut a).await.unwrap()["code"],
        "FLEET_DATA_UNAVAILABLE"
    );
    assert!(receive(&mut a).await.is_none());
    drop(a);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}

const A: &str = "source-A";
const B: &str = "target-B";
fn token(id: &str) -> String {
    format!("PUBLIC_TEST_SETUP_{id}")
}
fn enroll(r: &Relay, id: &str) {
    let h = super::super::hash(&token(id));
    r.store
        .put("device", id, &json!({"tokenHash":h,"paused":false}), 600)
        .unwrap();
    r.store
        .put("device_token", &h, &json!({"deviceId":id}), 600)
        .unwrap();
}
async fn start_server(
    native: bool,
) -> (
    tempfile::TempDir,
    String,
    Arc<Relay>,
    Arc<SetupBroker>,
    tokio::task::JoinHandle<()>,
) {
    let root = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root.path().join("relay.db"),
        &url,
        "PUBLIC TEST SETUP ADMIN PASSWORD",
    )
    .unwrap();
    enroll(&relay, A);
    enroll(&relay, B);
    let broker = Arc::new(SetupBroker::default());
    // Exact production router composition, but retain the registry for queue tests.
    let router = if native {
        relay
            .clone()
            .router_extra(crate::fleet::relay_channel::routes(Arc::new(
                FleetRelay::new(),
            )))
            .layer(axum::Extension(super::super::HistoryRouter))
            .layer(axum::Extension(broker.clone()))
    } else {
        relay.clone().router()
    };
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (root, url, relay, broker, task)
}
async fn receive(ws: &mut Client) -> Option<Value> {
    let end = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        match tokio::time::timeout_at(end, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["type"] == "ping" {
                    ws.send(Message::Text(
                        json!({"type":"pong","ts":v["ts"]}).to_string().into(),
                    ))
                    .await
                    .unwrap();
                    continue;
                }
                return Some(v);
            }
            Ok(Some(Ok(Message::Ping(p)))) => ws.send(Message::Pong(p)).await.unwrap(),
            Ok(Some(Ok(Message::Pong(_)))) => {}
            Err(error) => panic!("native setup probe observation deadline: {error}"),
            Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => return None,
            _ => panic!("unexpected native setup probe frame"),
        }
    }
}
async fn join(url: &str, id: &str, cap: Option<u64>, query: bool) -> Client {
    let mut endpoint = crate::transport::websocket_url(url).unwrap();
    if query {
        endpoint.set_query(Some("not-native=1"));
    }
    let mut ws = Network::direct()
        .websocket(endpoint, &token(id), WebSocketConfig::default())
        .await
        .unwrap()
        .unwrap();
    let mut hello = json!({"type":"hello","protocol":1,"device":{"deviceId":id},"tools":[]});
    if let Some(c) = cap {
        hello["fleetSetupProtocol"] = json!(c)
    }
    ws.send(Message::Text(hello.to_string().into()))
        .await
        .unwrap();
    ws
}
async fn native(url: &str, id: &str) -> Client {
    let mut ws = join(url, id, Some(1), false).await;
    let welcome = receive(&mut ws).await.unwrap();
    assert_eq!(welcome["fleetSetupProtocol"], 1);
    ws
}
async fn setup_socket(url: &str, id: &str, candidates: bool) -> Client {
    if !candidates {
        return native(url, id).await;
    }
    #[cfg(feature = "fleet-quic")]
    return candidate_relay_tests::candidate_socket(url, id).await;
    #[cfg(not(feature = "fleet-quic"))]
    unreachable!("candidate fixture is feature gated");
}
async fn history_native(url: &str, id: &str) -> Client {
    history_native_version(url, id, 1).await
}
async fn history_native_version(url: &str, id: &str, version: u16) -> Client {
    let mut endpoint = crate::transport::websocket_url(url).unwrap();
    endpoint.set_query(Some(&format!("history-native={version}")));
    let mut ws = Network::direct()
        .websocket(endpoint, &token(id), WebSocketConfig::default())
        .await
        .unwrap()
        .unwrap();
    ws.send(Message::Text(
        json!({"type":"hello","protocol":1,"device":{"deviceId":id},"tools":[],"fleetHistoryProtocol":version})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let welcome = receive(&mut ws).await.unwrap();
    assert_eq!(welcome["fleetHistoryProtocol"], version);
    ws
}
async fn send(ws: &mut Client, request: Value) {
    ws.send(Message::Text(
        json!({"type":"fleetSetup","request":request})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
}
#[tokio::test]
async fn native_history_protocol_is_explicit_bounded_and_socket_authenticated() {
    let (root, url, relay, _broker, server) = start_server(true).await;
    let mut source = history_native(&url, A).await;
    let mut target = history_native(&url, B).await;
    let id = Uuid::new_v4();
    source
        .send(Message::Text(
            json!({"type":"fleetHistory","request":{"stage":"offer","id":id,"peerDevice":B,"payload":"offer"}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let forwarded = receive(&mut target).await.unwrap();
    assert_eq!(forwarded["type"], "fleetHistory");
    assert_eq!(forwarded["fromDevice"], A);
    assert_eq!(forwarded["stage"], "offer");
    assert_eq!(forwarded["payload"], "offer");
    target
        .send(Message::Text(
            json!({"type":"fleetHistory","request":{"stage":"result","id":id,"peerDevice":A,"payload":"result"}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let returned = receive(&mut source).await.unwrap();
    assert_eq!(returned["fromDevice"], B);
    assert_eq!(returned["stage"], "result");
    assert_eq!(returned["payload"], "result");
    drop(source);
    drop(target);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}

#[tokio::test]
async fn history_v2_forwards_source_acceptance_only_between_v2_peers() {
    let (root, url, relay, _broker, server) = start_server(true).await;
    let mut source = history_native_version(&url, A, 2).await;
    let mut target = history_native_version(&url, B, 2).await;
    let id = Uuid::new_v4();
    source.send(Message::Text(json!({"type":"fleetHistory","request":{"stage":"accepted","id":id,"peerDevice":B,"payload":"source-signature"}}).to_string().into())).await.unwrap();
    let frame = receive(&mut target).await.unwrap();
    assert_eq!(frame["stage"], "accepted");
    assert_eq!(frame["fromDevice"], A);
    assert_eq!(frame["payload"], "source-signature");
    drop(source);
    drop(target);
    offline(&relay).await;

    let mut source = history_native_version(&url, A, 2).await;
    let mut target = history_native_version(&url, B, 1).await;
    source.send(Message::Text(json!({"type":"fleetHistory","request":{"stage":"accepted","id":Uuid::new_v4(),"peerDevice":B,"payload":"must-not-forward"}}).to_string().into())).await.unwrap();
    assert!(
        timeout(Duration::from_millis(150), receive(&mut target))
            .await
            .is_err()
    );
    assert!(receive(&mut source).await.is_none());
    drop(source);
    drop(target);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}

#[tokio::test]
async fn default_router_does_not_negotiate_history_protocol() {
    let (root, url, relay, _broker, server) = start_server(false).await;
    let mut ws = join(&url, A, None, false).await;
    let welcome = receive(&mut ws).await.unwrap();
    assert!(welcome.get("fleetHistoryProtocol").is_none());
    drop(ws);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}

async fn offline(relay: &Relay) {
    timeout(Duration::from_secs(5), async {
        loop {
            if relay.devices.lock().unwrap().is_empty() {
                break;
            }
            tokio::task::yield_now().await
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn native_tcp_ws_forwards_three_phases_and_rejects_replay_replacement_pause_and_queue_overflow()
 {
    let (root, url, relay, broker, server) = start_server(true).await;
    let mut a = native(&url, A).await;
    let mut b = native(&url, B).await;
    let id = Uuid::new_v4();
    let offer = public_offer(A, B, 1);
    let response = public_response(&offer);
    let confirmation = public_confirmation(&response);
    send(
        &mut a,
        json!({"stage":"offer","id":id,"peerDevice":B,"payload":offer}),
    )
    .await;
    let v = receive(&mut b).await.unwrap();
    assert_eq!(v["fromDevice"], A);
    assert_eq!(v["stage"], "offer");
    assert_eq!(v["payload"], offer);
    send(
        &mut b,
        json!({"stage":"response","id":id,"payload":response}),
    )
    .await;
    let v = receive(&mut a).await.unwrap();
    assert_eq!(v["fromDevice"], B);
    assert_eq!(v["stage"], "response");
    assert_eq!(v["payload"], response);
    send(
        &mut a,
        json!({"stage":"confirmation","id":id,"payload":confirmation}),
    )
    .await;
    assert_eq!(receive(&mut b).await.unwrap()["payload"], confirmation);
    // Same binding under a new correlation id does NOT reopen a route.
    send(
        &mut a,
        json!({"stage":"offer","id":Uuid::new_v4(),"peerDevice":B,"payload":offer}),
    )
    .await;
    assert!(receive(&mut a).await.is_none());
    drop(a);
    let mut a = native(&url, A).await;
    let old = relay
        .devices
        .lock()
        .unwrap()
        .get(A)
        .unwrap()
        .generation
        .clone();
    let id = Uuid::new_v4();
    let offer = public_offer(A, B, 2);
    let response = public_response(&offer);
    send(
        &mut a,
        json!({"stage":"offer","id":id,"peerDevice":B,"payload":offer}),
    )
    .await;
    assert!(receive(&mut b).await.is_some());
    let mut replacement = native(&url, A).await;
    assert_ne!(
        relay.devices.lock().unwrap().get(A).unwrap().generation,
        old
    );
    send(
        &mut b,
        json!({"stage":"response","id":id,"payload":response}),
    )
    .await;
    assert!(receive(&mut b).await.is_none());
    assert!(
        timeout(Duration::from_millis(150), receive(&mut replacement))
            .await
            .is_err(),
        "old-generation response leaked to replacement socket"
    );
    drop(a);
    drop(b);
    let mut b = native(&url, B).await;
    // Synthetic full queue isolates enqueue failure; NOT a TCP sink-Pending test.
    enroll(&relay, "queue-target");
    let (tx, _rx) = mpsc::channel(1);
    tx.try_send(Outbound::Frame(json!({"type":"PUBLIC_TEST_QUEUE_FILL"})))
        .ok()
        .unwrap();
    relay.devices.lock().unwrap().insert(
        "queue-target".into(),
        Connected {
            generation: "queue-generation".into(),
            tools: vec![],
            tx,
            token_hash: super::super::hash(&token("queue-target")),
            setup_scope: Some(broker.scope()),
            route_scope: None,
            #[cfg(feature = "fleet-quic")]
            candidate_enabled: false,
            history_enabled: false,
            history_version: None,
        },
    );
    let before = broker.counts();
    let source_gen = relay
        .devices
        .lock()
        .unwrap()
        .get(A)
        .unwrap()
        .generation
        .clone();
    let raw=json!({"type":"fleetSetup","request":{"stage":"offer","id":Uuid::new_v4(),"peerDevice":"queue-target","payload":public_offer(A,"queue-target",3)}}).to_string();
    assert!(
        forward(&relay, &broker, None, A, &source_gen, &raw)
            .await
            .is_err()
    );
    let after = broker.counts();
    assert_eq!(after.0, before.0);
    assert_eq!(after.1, before.1 + 1);
    relay.devices.lock().unwrap().remove("queue-target");
    relay
        .store
        .put(
            "device",
            A,
            &json!({"tokenHash":super::super::hash(&token(A)),"paused":true}),
            600,
        )
        .unwrap();
    send(
        &mut replacement,
        json!({"stage":"offer","id":Uuid::new_v4(),"peerDevice":B,"payload":public_offer(A,B,4)}),
    )
    .await;
    assert!(receive(&mut replacement).await.is_none());
    assert!(
        timeout(Duration::from_millis(150), receive(&mut b))
            .await
            .is_err()
    );
    drop(replacement);
    drop(b);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}
#[tokio::test]
async fn default_router_and_unnegotiated_or_queried_native_hello_do_not_enable_setup() {
    let (root, url, relay, _broker, server) = start_server(false).await;
    let mut legacy = join(&url, A, None, false).await;
    let v = receive(&mut legacy).await.unwrap();
    assert_eq!(v["type"], "welcome");
    assert!(v.get("fleetSetupProtocol").is_none());
    let mut denied = join(&url, B, Some(1), false).await;
    let error = receive(&mut denied).await.unwrap();
    assert_eq!(error["code"], "FLEET_SETUP_UNAVAILABLE");
    assert_eq!(error["fatal"], true);
    assert!(receive(&mut denied).await.is_none());
    drop(denied);
    drop(legacy);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
    let (root, url, relay, _broker, server) = start_server(true).await;
    let mut denied = join(&url, A, Some(2), false).await;
    assert_eq!(
        receive(&mut denied).await.unwrap()["code"],
        "FLEET_SETUP_UNAVAILABLE"
    );
    assert!(receive(&mut denied).await.is_none());
    drop(denied);
    let mut denied = join(&url, A, Some(1), true).await;
    assert_eq!(
        receive(&mut denied).await.unwrap()["code"],
        "FLEET_SETUP_UNAVAILABLE"
    );
    assert!(receive(&mut denied).await.is_none());
    drop(denied);
    let mut legacy = join(&url, A, None, false).await;
    assert!(receive(&mut legacy).await.is_some());
    send(
        &mut legacy,
        json!({"stage":"offer","id":Uuid::new_v4(),"peerDevice":B,"payload":public_offer(A,B,5)}),
    )
    .await;
    assert!(receive(&mut legacy).await.is_none());
    drop(legacy);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}
#[cfg(feature = "fleet-core")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_backend_rejects_duplicate_request_id_without_second_worker() {
    use crate::fleet::history_query::{HistorySource, HistoryTaskSelector, backend_fixture};

    let fixture = backend_fixture(b"abc");
    let source_db_before = std::fs::read(&fixture.source_db).unwrap();
    let target_db_before = std::fs::read(&fixture.target_db).unwrap();
    let target_before = std::fs::read(&fixture.job.destination_path).unwrap();
    let source_approval = fixture
        .a
        .approve_source(
            fixture.job.clone(),
            HistoryTaskSelector::Task(fixture.task),
            HistorySource::Existing(&fixture.source_db),
        )
        .unwrap();
    let target_approval = fixture
        .b
        .approve_target_history(fixture.job.clone(), &fixture.target_db)
        .unwrap();
    let duplicate_source_approval = fixture
        .a
        .approve_source(
            fixture.job.clone(),
            HistoryTaskSelector::Task(fixture.task),
            HistorySource::Existing(&fixture.source_db),
        )
        .unwrap();
    let duplicate_target_approval = fixture
        .b
        .approve_target_history(fixture.job.clone(), &fixture.target_db)
        .unwrap();
    let (source_backend, _source_outbox) =
        fixture.ra.open_fleet_history_backend(fixture.a).unwrap();
    let (target_backend, _target_outbox) =
        fixture.rb.open_fleet_history_backend(fixture.b).unwrap();
    let request_id = Uuid::new_v4();
    let source_result = source_backend
        .start_source(request_id, source_approval)
        .unwrap();
    let target_result = target_backend
        .arm_target(request_id, target_approval)
        .unwrap();
    let source_duplicate = source_backend.start_source(request_id, duplicate_source_approval);
    let target_duplicate = target_backend.arm_target(request_id, duplicate_target_approval);
    assert!(source_duplicate.is_err());
    assert!(target_duplicate.is_err());
    let source_snapshot = source_backend.snapshot(request_id).unwrap();
    let target_snapshot = target_backend.snapshot(request_id).unwrap();
    assert_eq!(source_snapshot.id, request_id);
    assert_eq!(target_snapshot.id, request_id);
    assert!(matches!(
        source_snapshot.phase,
        crate::fleet::history_query_backend::HistoryBackendPhase::Queued
            | crate::fleet::history_query_backend::HistoryBackendPhase::Running
    ));
    assert!(matches!(
        target_snapshot.phase,
        crate::fleet::history_query_backend::HistoryBackendPhase::Queued
            | crate::fleet::history_query_backend::HistoryBackendPhase::Running
    ));
    drop(source_result);
    drop(target_result);
    fixture.ra.shutdown_fleet_host().await.unwrap();
    fixture.rb.shutdown_fleet_host().await.unwrap();
    assert_eq!(std::fs::read(&fixture.source_db).unwrap(), source_db_before);
    assert_eq!(std::fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        std::fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "HISTORY_DUPLICATE request_id={} source_phase={:?} target_phase={:?}",
        request_id, source_snapshot.phase, target_snapshot.phase
    );
}

#[cfg(feature = "fleet-core")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_agent_sessions_drive_history_backend_over_authenticated_ws() {
    use crate::{
        fleet::{
            history_query::{HistorySource, HistoryTaskSelector, backend_fixture},
            history_query_backend::HistoryBackendOutcome,
        },
        transport::{Credentials, HistorySession, run_with_history_observed_until},
    };
    let fixture = backend_fixture(b"abc");
    let source_db = fixture.source_db.clone();
    let target_db = fixture.target_db.clone();
    let source_approval = fixture
        .a
        .approve_source(
            fixture.job.clone(),
            HistoryTaskSelector::Task(fixture.task),
            HistorySource::Existing(&source_db),
        )
        .unwrap();
    let target_approval = fixture
        .b
        .approve_target_history(fixture.job.clone(), &target_db)
        .unwrap();
    let (source_backend, source_outbox) = fixture.ra.open_fleet_history_backend(fixture.a).unwrap();
    let (target_backend, target_outbox) = fixture.rb.open_fleet_history_backend(fixture.b).unwrap();
    let request_id = Uuid::new_v4();
    let (root, url, relay, _broker, server) = start_server(true).await;
    enroll(&relay, "a");
    enroll(&relay, "b");
    let source_result = source_backend
        .start_source(request_id, source_approval)
        .unwrap();
    let target_result = target_backend
        .arm_target(request_id, target_approval)
        .unwrap();
    let source_history = HistorySession::new(source_backend, source_outbox).unwrap();
    let target_history = HistorySession::new(target_backend, target_outbox).unwrap();
    let source_creds = Credentials {
        relay_url: url.clone(),
        device_id: "a".into(),
        device_token: token("a"),
        name: "history-source".into(),
        paired_at: "test".into(),
    };
    let target_creds = Credentials {
        relay_url: url,
        device_id: "b".into(),
        device_token: token("b"),
        name: "history-target".into(),
        paired_at: "test".into(),
    };
    let (source_stop, source_stop_rx) = tokio::sync::watch::channel(false);
    let (target_stop, target_stop_rx) = tokio::sync::watch::channel(false);
    let source_runtime = fixture.ra.clone();
    let target_runtime = fixture.rb.clone();
    let (connected, mut ready) = tokio::sync::watch::channel(false);
    let target_task = tokio::spawn(async move {
        run_with_history_observed_until(
            target_runtime,
            &target_creds,
            target_history,
            &|event| {
                if matches!(event, crate::transport::AgentEvent::Connected) {
                    connected.send_replace(true);
                }
            },
            target_stop_rx,
        )
        .await
    });
    timeout(Duration::from_secs(8), ready.wait_for(|ready| *ready))
        .await
        .expect("target history login deadline")
        .expect("target history login failed");
    let source_task = tokio::spawn(async move {
        run_with_history_observed_until(
            source_runtime,
            &source_creds,
            source_history,
            &|_| {},
            source_stop_rx,
        )
        .await
    });
    let source_outcome = tokio::time::timeout(Duration::from_secs(12), source_result).await;
    let target_outcome = tokio::time::timeout(Duration::from_secs(12), target_result).await;
    let _ = source_stop.send(true);
    let _ = target_stop.send(true);
    tokio::time::timeout(Duration::from_secs(5), source_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), target_task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let source_outcome = source_outcome.unwrap().unwrap();
    let target_outcome = target_outcome.unwrap().unwrap();
    assert!(
        source_outcome.is_ok(),
        "source backend failed: {source_outcome:?}"
    );
    assert!(
        target_outcome.is_ok(),
        "target backend failed: {target_outcome:?}"
    );
    let source_outcome = source_outcome.unwrap();
    let target_outcome = target_outcome.unwrap();
    assert!(matches!(
        source_outcome,
        HistoryBackendOutcome::SourceObservation(_)
    ));
    assert!(matches!(
        target_outcome,
        HistoryBackendOutcome::TargetReplyWritten
    ));
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}
#[cfg(feature = "fleet-core")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_result_rejected_after_target_pause_does_not_claim_peer_consumption() {
    use crate::{
        fleet::history_query::{HistorySource, HistoryTaskSelector, backend_fixture},
        transport::{Credentials, HistorySession, run_with_history_observed_until},
    };

    let fixture = backend_fixture(b"abc");
    let source_db = fixture.source_db.clone();
    let target_db = fixture.target_db.clone();
    let source_approval = fixture
        .a
        .approve_source(
            fixture.job.clone(),
            HistoryTaskSelector::Task(fixture.task),
            HistorySource::Existing(&source_db),
        )
        .unwrap();
    let target_approval = fixture
        .b
        .approve_target_history(fixture.job.clone(), &target_db)
        .unwrap();
    let (source_backend, source_outbox) = fixture.ra.open_fleet_history_backend(fixture.a).unwrap();
    let (target_backend, target_outbox) = fixture.rb.open_fleet_history_backend(fixture.b).unwrap();
    let request_id = Uuid::new_v4();
    let (root, url, relay, _broker, server) = start_server(true).await;
    enroll(&relay, "a");
    enroll(&relay, "b");
    relay.set_history_result_delay_for_test(1_000);
    let result_ready = relay.history_result_ready_for_test();

    let source_result = source_backend
        .start_source(request_id, source_approval)
        .unwrap();
    let target_result = target_backend
        .arm_target(request_id, target_approval)
        .unwrap();
    let source_history = HistorySession::new(source_backend, source_outbox).unwrap();
    let target_history = HistorySession::new(target_backend, target_outbox).unwrap();
    let source_creds = Credentials {
        relay_url: url.clone(),
        device_id: "a".into(),
        device_token: token("a"),
        name: "history-source-pause-negative".into(),
        paired_at: "test".into(),
    };
    let target_creds = Credentials {
        relay_url: url,
        device_id: "b".into(),
        device_token: token("b"),
        name: "history-target-pause-negative".into(),
        paired_at: "test".into(),
    };
    let (source_stop, source_stop_rx) = tokio::sync::watch::channel(false);
    let (target_stop, target_stop_rx) = tokio::sync::watch::channel(false);
    let source_runtime = fixture.ra.clone();
    let target_runtime = fixture.rb.clone();
    #[derive(Default)]
    struct SessionProbe {
        welcomed: std::sync::atomic::AtomicU64,
        exited: std::sync::atomic::AtomicU64,
    }
    impl SessionProbe {
        fn event(&self, event: crate::transport::AgentEvent, start: std::time::Instant) {
            if matches!(event, crate::transport::AgentEvent::Connected) {
                self.welcomed
                    .store(Self::stamp(start), std::sync::atomic::Ordering::Relaxed);
            }
        }
        fn stamp(start: std::time::Instant) -> u64 {
            u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX - 1) + 1
        }
        fn snapshot(&self) -> (u64, u64) {
            use std::sync::atomic::Ordering::Relaxed;
            (self.welcomed.load(Relaxed), self.exited.load(Relaxed))
        }
    }
    let start = std::time::Instant::now();
    let source_probe = Arc::new(SessionProbe::default());
    let target_probe = Arc::new(SessionProbe::default());
    let source_observe = source_probe.clone();
    let target_observe = target_probe.clone();
    let target_ready = Arc::new(tokio::sync::Notify::new());
    let signal_ready = target_ready.clone();
    let target_delay_ms = std::env::var("FERROC_TEST_HISTORY_TARGET_STARTUP_MS")
        .map(|value| value.parse::<u64>().expect("target startup delay integer"))
        .unwrap_or(0);
    assert!(target_delay_ms <= 3000, "bounded test-only startup delay");
    let mut target_task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(target_delay_ms)).await;
        let result = run_with_history_observed_until(
            target_runtime,
            &target_creds,
            target_history,
            &|event| {
                let connected = matches!(event, crate::transport::AgentEvent::Connected);
                target_observe.event(event, start);
                if connected {
                    signal_ready.notify_one();
                }
            },
            target_stop_rx,
        )
        .await;
        target_observe.exited.store(
            SessionProbe::stamp(start),
            std::sync::atomic::Ordering::Relaxed,
        );
        result
    });

    // The source already owns a queued offer. Start its connection only after
    // the target's real welcome proves its authenticated relay registration.
    // This is bounded fixture setup, not an extension of the result gate below.
    let target_online = tokio::time::timeout(Duration::from_secs(5), target_ready.notified()).await;
    if target_online.is_err() {
        let _ = source_stop.send(true);
        let _ = target_stop.send(true);
        target_task.abort();
        let _ = target_task.await;
        drop(source_history);
        fixture.ra.shutdown().await;
        fixture.rb.shutdown().await;
        offline(&relay).await;
        server.abort();
        let _ = server.await;
        panic!("target session never received authenticated welcome");
    }
    assert_ne!(target_probe.snapshot().0, 0);

    let mut source_task = tokio::spawn(async move {
        let result = run_with_history_observed_until(
            source_runtime,
            &source_creds,
            source_history,
            &|event| source_observe.event(event, start),
            source_stop_rx,
        )
        .await;
        source_observe.exited.store(
            SessionProbe::stamp(start),
            std::sync::atomic::Ordering::Relaxed,
        );
        result
    });
    let gate = tokio::time::timeout(Duration::from_secs(5), result_ready.notified()).await;
    let gate_us = start.elapsed().as_micros();
    let source_at_gate = source_probe.snapshot();
    let target_at_gate = target_probe.snapshot();
    if gate.is_err() {
        eprintln!(
            "HISTORY_PAUSE_DIAG result_gate=false elapsed_us={gate_us} source_welcome_exit_us1={source_at_gate:?} target_welcome_exit_us1={target_at_gate:?}"
        );
    }
    if gate.is_err() {
        let _ = source_stop.send(true);
        let _ = target_stop.send(true);
        source_task.abort();
        target_task.abort();
        let source_exit = source_task.await;
        let target_exit = target_task.await;
        eprintln!("HISTORY_PAUSE_SESSION source={source_exit:?} target={target_exit:?}");
        fixture.ra.shutdown().await;
        fixture.rb.shutdown().await;
        offline(&relay).await;
        server.abort();
        let _ = server.await;
        panic!("relay did not reach result delivery gate");
    }
    relay
        .store
        .put(
            "device",
            "b",
            &json!({"tokenHash": super::super::hash(&token("b")), "paused": true}),
            600,
        )
        .unwrap();
    relay.disconnect("b");
    relay.disconnect("a");
    eprintln!(
        "HISTORY_PAUSE_DIAG result_gate=true elapsed_us={gate_us} source_welcome_exit_us1={source_at_gate:?} target_welcome_exit_us1={target_at_gate:?}"
    );

    let target_outcome = tokio::time::timeout(Duration::from_secs(8), target_result)
        .await
        .expect("paused target result did not terminate")
        .expect("target backend completion channel was unexpectedly closed");
    assert!(
        matches!(
            target_outcome,
            Ok(crate::fleet::history_query_backend::HistoryBackendOutcome::TargetReplyWritten)
        ),
        "target local transport outcome changed unexpectedly: {target_outcome:?}"
    );

    let source_outcome = tokio::time::timeout(Duration::from_secs(8), source_result)
        .await
        .expect("paused source result did not terminate");
    assert!(
        matches!(source_outcome, Ok(Err(_)) | Err(_)),
        "source must not receive a history observation after target result rejection: {source_outcome:?}"
    );

    let _ = source_stop.send(true);
    let _ = target_stop.send(true);
    if tokio::time::timeout(Duration::from_secs(5), &mut source_task)
        .await
        .is_err()
    {
        source_task.abort();
    }
    if tokio::time::timeout(Duration::from_secs(5), &mut target_task)
        .await
        .is_err()
    {
        target_task.abort();
    }
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root);
}

fn history_tls_acceptor() -> tokio_rustls::TlsAcceptor {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(
            include_bytes!("../../tests/fixtures/proxy-test-leaf.der").to_vec(),
        )],
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            include_bytes!("../../tests/fixtures/proxy-test-key.der").to_vec(),
        )),
    )
    .unwrap();
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

// The front end only accepts the source connection and forwards decrypted bytes
// to the same loopback Relay used by the target.
#[derive(Default)]
struct HistoryTlsFrontendObservation {
    aborted: std::sync::atomic::AtomicUsize,
    accepted: std::sync::atomic::AtomicUsize,
    aborted_ready: tokio::sync::Notify,
}
async fn history_tls_frontend(
    relay: &str,
) -> (
    String,
    tokio::task::JoinHandle<()>,
    Arc<HistoryTlsFrontendObservation>,
) {
    let upstream = crate::transport::relay_url(relay)
        .unwrap()
        .socket_addrs(|| None)
        .unwrap()[0];
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let observation = Arc::new(HistoryTlsFrontendObservation::default());
    let observed = observation.clone();
    let frontend = tokio::spawn(async move {
        // A bounded test frontend may see a TCP peer abort before any TLS.
        // Only a completed TLS stream is ever connected to the real Relay.
        for _ in 0..4 {
            let (socket, _) = listener.accept().await.unwrap();
            let mut tls = match history_tls_acceptor().accept(socket).await {
                Ok(tls) => tls,
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::ConnectionAborted
                            | std::io::ErrorKind::ConnectionReset
                            | std::io::ErrorKind::UnexpectedEof
                            | std::io::ErrorKind::BrokenPipe
                    ) =>
                {
                    observed
                        .aborted
                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    observed.aborted_ready.notify_one();
                    continue;
                }
                Err(error) => panic!("history test frontend TLS failed: {error}"),
            };
            observed
                .accepted
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut relay = tokio::net::TcpStream::connect(upstream).await.unwrap();
            let _ = tokio::io::copy_bidirectional(&mut tls, &mut relay).await;
            return;
        }
        panic!("history test frontend exhausted four aborted TCP preludes");
    });
    (format!("https://{address}"), frontend, observation)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_active_wss_disconnect_ends_the_stock_history_session() {
    run_history_active_wss_case(false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_wss_frontend_rejects_aborted_tcp_before_single_valid_session() {
    run_history_active_wss_case(true).await;
}
async fn run_history_active_wss_case(abort_prelude: bool) {
    use crate::{
        fleet::{
            history_query::{
                HistoryQueryPeer, HistorySource, HistoryTaskSelector, backend_fixture,
            },
            history_query_backend::HistoryBackendOutcome,
            identity::EndpointSlot,
            journal::RemoteAckDelivery,
        },
        runtime::Runtime,
        transport::{
            AgentEvent, Credentials, HistorySession, run_with_history,
            run_with_history_observed_until,
        },
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    for cut_wss in [false, true] {
        let fixture = backend_fixture(b"abc");
        let paths = [
            fixture.source_db.clone(),
            fixture.target_db.clone(),
            std::path::PathBuf::from(&fixture.job.destination_path),
        ];
        let before = paths.each_ref().map(|path| std::fs::read(path).unwrap());
        let (root, relay_url, relay, _broker, server) = start_server(true).await;
        enroll(&relay, "a");
        enroll(&relay, "b");
        let (wss_origin, frontend, tls_observation) = history_tls_frontend(&relay_url).await;
        if abort_prelude {
            let address = crate::transport::relay_url(&wss_origin)
                .unwrap()
                .socket_addrs(|| None)
                .unwrap()[0];
            drop(tokio::net::TcpStream::connect(address).await.unwrap());
            timeout(
                Duration::from_secs(2),
                tls_observation.aborted_ready.notified(),
            )
            .await
            .expect("test TCP prelude was not rejected before source startup");
        }
        let result_ready = relay.history_result_ready_for_test();
        if cut_wss {
            relay.set_history_result_delay_for_test(2_000);
        }

        let trusted_ca = fixture._temp.path().join("history-test-ca.pem");
        std::fs::write(
            &trusted_ca,
            include_bytes!("../../tests/fixtures/proxy-test-root.pem"),
        )
        .unwrap();
        let mut policy = fixture.ra.policy.clone();
        policy.network = Network::direct().with_ca_file(&trusted_ca).unwrap();
        let source_runtime = Arc::new(Runtime::new(policy));
        fixture
            .ia
            .set_peer_endpoint("b", EndpointSlot::Primary, &wss_origin, &fixture.bf)
            .unwrap();
        let source_scope = source_runtime
            .open_fleet_history_queries(
                fixture.ia.clone(),
                HistoryQueryPeer {
                    device: "b".into(),
                    fingerprint: fixture.bf.clone(),
                    slot: EndpointSlot::Primary,
                },
            )
            .unwrap();
        let source_approval = source_scope
            .approve_source(
                fixture.job.clone(),
                HistoryTaskSelector::Task(fixture.task),
                HistorySource::Existing(&fixture.source_db),
            )
            .unwrap();
        let target_approval = fixture
            .b
            .approve_target_history(fixture.job.clone(), &fixture.target_db)
            .unwrap();
        let (source_backend, source_outbox) = source_runtime
            .open_fleet_history_backend(source_scope)
            .unwrap();
        let (target_backend, target_outbox) =
            fixture.rb.open_fleet_history_backend(fixture.b).unwrap();
        let request = Uuid::new_v4();
        let source_result = source_backend
            .start_source(request, source_approval)
            .unwrap();
        let target_result = target_backend.arm_target(request, target_approval).unwrap();
        let source_history = HistorySession::new(source_backend, source_outbox).unwrap();
        let target_history = HistorySession::new(target_backend, target_outbox).unwrap();
        let credentials = |device: &str, url: String| Credentials {
            relay_url: url,
            device_id: device.into(),
            device_token: token(device),
            name: device.into(),
            paired_at: "test".into(),
        };
        let (stop_target, target_rx) = tokio::sync::watch::channel(false);
        let (target_connected, mut target_ready) = tokio::sync::watch::channel(false);
        let target_runtime = fixture.rb.clone();
        let target_creds = credentials("b", relay_url);
        let target_task = tokio::spawn(async move {
            run_with_history_observed_until(
                target_runtime,
                &target_creds,
                target_history,
                &|event| {
                    if matches!(event, AgentEvent::Connected) {
                        target_connected.send_replace(true);
                    }
                },
                target_rx,
            )
            .await
        });
        timeout(
            Duration::from_secs(5),
            target_ready.wait_for(|ready| *ready),
        )
        .await
        .unwrap()
        .unwrap();

        let (stop_source, source_rx) = tokio::sync::watch::channel(false);
        let connects = Arc::new(AtomicUsize::new(0));
        let welcomes = Arc::new(AtomicUsize::new(0));
        let source_creds = credentials("a", wss_origin);
        let mut source_task = tokio::spawn({
            let connects = connects.clone();
            let welcomes = welcomes.clone();
            async move {
                if cut_wss {
                    return run_with_history(source_runtime, &source_creds, source_history, false)
                        .await;
                }
                run_with_history_observed_until(
                    source_runtime,
                    &source_creds,
                    source_history,
                    &|event| match event {
                        AgentEvent::Connecting => {
                            connects.fetch_add(1, Ordering::Relaxed);
                        }
                        AgentEvent::Connected => {
                            welcomes.fetch_add(1, Ordering::Relaxed);
                        }
                        _ => {}
                    },
                    source_rx,
                )
                .await
            }
        });
        tokio::select! {
            ready = timeout(Duration::from_secs(8), result_ready.notified()) => ready.expect("relayed result was never ready"),
            ended = &mut source_task => panic!("stock source ended before relay result: {ended:?}"),
        }
        assert_eq!(tls_observation.accepted.load(Ordering::SeqCst), 1);
        if abort_prelude {
            assert!(tls_observation.aborted.load(Ordering::SeqCst) >= 1);
        }
        println!(
            "HISTORY_TLS_FRONTEND valid_sessions=1 aborted_preludes={} injected={abort_prelude}",
            tls_observation.aborted.load(Ordering::SeqCst)
        );
        let frontend = if cut_wss {
            frontend.abort();
            assert!(frontend.await.unwrap_err().is_cancelled());
            None
        } else {
            Some(frontend)
        };
        let source_outcome = timeout(Duration::from_secs(8), source_result)
            .await
            .unwrap()
            .unwrap();
        let target_outcome = timeout(Duration::from_secs(5), target_result)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(matches!(
            target_outcome,
            HistoryBackendOutcome::TargetReplyWritten
        ));
        if cut_wss {
            assert!(source_outcome.is_err());
        } else {
            let HistoryBackendOutcome::SourceObservation(observed) = source_outcome.unwrap() else {
                panic!("source did not observe the real target receipt");
            };
            assert_eq!(
                observed.target_history().unwrap().receipt(),
                Some(&fixture.receipt)
            );
            assert_eq!(observed.remote_ack_delivery(), RemoteAckDelivery::Unknown);
            stop_source.send(true).unwrap();
        }
        let source_exit = timeout(Duration::from_secs(4), &mut source_task).await;
        if source_exit.is_err() {
            source_task.abort();
            let _ = source_task.await;
        }
        let source_exit = source_exit
            .expect("history source supervisor did not terminate after WSS disconnect")
            .unwrap();
        assert_eq!(source_exit.is_err(), cut_wss);
        if !cut_wss {
            assert_eq!(connects.load(Ordering::Relaxed), 1);
            assert_eq!(welcomes.load(Ordering::Relaxed), 1);
        }
        stop_target.send(true).unwrap();
        timeout(Duration::from_secs(6), target_task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Some(frontend) = frontend {
            timeout(Duration::from_secs(5), frontend)
                .await
                .unwrap()
                .unwrap();
        }
        offline(&relay).await;
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        drop(root);
        assert_eq!(
            paths.each_ref().map(|path| std::fs::read(path).unwrap()),
            before
        );
        println!(
            "HISTORY_ACTIVE_WSS cut={cut_wss} source_session_error={} source_supervisor_terminated=true target_reply_written=true original_bytes_equal=true",
            source_exit.is_err()
        );
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct IndependentHistoryProcessConfig {
    root: std::path::PathBuf,
    identity_root: std::path::PathBuf,
    fleet: Uuid,
    device: String,
    peer_device: String,
    peer_fingerprint: String,
    relay_url: String,
    token: String,
    job: crate::fleet::job::JobSpec,
    source_db: std::path::PathBuf,
    target_db: std::path::PathBuf,
    task: Uuid,
    request_id: Uuid,
    output: std::path::PathBuf,
    role: String,
    expect_failure: bool,
    startup_delay_ms: u64,
}

async fn run_independent_history_process(config_path: &std::path::Path) -> anyhow::Result<()> {
    run_independent_history_process_with_mode(config_path, false).await
}

async fn run_independent_history_process_with_mode(
    config_path: &std::path::Path,
    with_acceptance: bool,
) -> anyhow::Result<()> {
    use crate::{
        config::Policy,
        fleet::{
            history_query::{HistoryQueryPeer, HistorySource, HistoryTaskSelector},
            history_query_backend::HistoryBackendOutcome,
            identity::{EndpointSlot, Fingerprint, IdentityStore, Protection},
            source_task_journal::SourceTaskJournal,
        },
        runtime::Runtime,
        transport::{Credentials, HistorySession, run_with_history_observed_until},
    };
    use std::sync::Arc;
    use zeroize::Zeroizing;

    let config: IndependentHistoryProcessConfig =
        serde_json::from_slice(&std::fs::read(config_path)?)?;
    let key = match config.device.as_str() {
        "a" => [0x41; 32],
        "b" => [0x42; 32],
        _ => anyhow::bail!("unexpected independent history device"),
    };
    let identity = Arc::new(IdentityStore::open(
        &config.identity_root,
        Protection::supplied_key(Zeroizing::new(key))?,
        config.fleet,
        &config.device,
    )?);
    let mut policy = Policy::new(vec![config.root.clone()], false)?;
    policy.allow_transfers = false;
    let runtime = Arc::new(Runtime::new(policy));
    let scope = runtime.open_fleet_history_queries(
        identity.clone(),
        HistoryQueryPeer {
            device: config.peer_device.clone(),
            fingerprint: Fingerprint::parse_hex(&config.peer_fingerprint)?,
            slot: EndpointSlot::Primary,
        },
    )?;
    let (backend, outbox) = runtime.open_fleet_history_backend(scope)?;
    let runtime_scope = backend.scope();
    let identity_for_revoke = identity.clone();
    let approval = if config.role == "source" {
        backend.local_scope().approve_source(
            config.job.clone(),
            HistoryTaskSelector::Task(config.task),
            HistorySource::Existing(&config.source_db),
        )?
    } else {
        backend
            .local_scope()
            .approve_target_history(config.job.clone(), &config.target_db)?
    };
    if std::env::var_os("FERROC_HISTORY_REVOKE_PEER").is_some() {
        anyhow::ensure!(
            identity_for_revoke.revoke_peer(
                &config.peer_device,
                &Fingerprint::parse_hex(&config.peer_fingerprint)?,
            )?,
            "peer revoke did not remove the expected peer"
        );
    }
    if std::env::var_os("FERROC_HISTORY_DRIFT_ENDPOINT").is_some() {
        identity_for_revoke.set_peer_endpoint(
            &config.peer_device,
            EndpointSlot::Primary,
            "https://changed.example",
            &Fingerprint::parse_hex(&config.peer_fingerprint)?,
        )?;
    }
    let result = match match (config.role.as_str(), with_acceptance) {
        ("source", true) => backend.start_source_with_consumption(config.request_id, approval),
        ("target", true) => backend.arm_target_with_consumption(config.request_id, approval),
        ("source", false) => backend.start_source(config.request_id, approval),
        ("target", false) => backend.arm_target(config.request_id, approval),
        _ => anyhow::bail!("unexpected independent history role"),
    } {
        Ok(result) => result,
        Err(error) => {
            anyhow::ensure!(
                config.expect_failure,
                "history backend admission failed unexpectedly: {error:#}"
            );
            std::fs::write(
                &config.output,
                serde_json::to_vec_pretty(&serde_json::json!({
                    "pid": std::process::id(),
                    "role": config.role,
                    "outcome": {
                        "kind": "error",
                        "error": format!("{error:#}")
                    },
                    "sessionError": null
                }))?,
            )?;
            runtime.shutdown().await;
            return Ok(());
        }
    };
    let source_history = if config.role == "source" {
        Some(Arc::new(SourceTaskJournal::open(&config.source_db)?))
    } else {
        None
    };
    let mut history = if with_acceptance {
        HistorySession::new_with_consumption(backend, outbox)?
    } else {
        HistorySession::new(backend, outbox)?
    };
    if let Some(journal) = source_history.clone() {
        history = history
            .with_source_history(journal)
            .with_report_request_id(config.request_id);
    }
    if config.startup_delay_ms != 0 {
        tokio::time::sleep(std::time::Duration::from_millis(config.startup_delay_ms)).await;
    }
    let credentials = Credentials {
        relay_url: config.relay_url,
        device_id: config.device.clone(),
        device_token: config.token,
        name: format!("independent-history-{}", config.role),
        paired_at: "test".into(),
    };
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let session_runtime = runtime.clone();
    let session = tokio::spawn(async move {
        run_with_history_observed_until(session_runtime, &credentials, history, &|_| {}, stop_rx)
            .await
    });
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(20), result).await;
    let mut unexpected_failure = None;
    let outcome = match outcome {
        Ok(Ok(Ok(value))) => {
            if config.expect_failure {
                unexpected_failure =
                    Some("expected independent history failure, received success".to_owned());
            }
            if config.role == "source"
                && let HistoryBackendOutcome::SourceObservation(observation) = &value
            {
                observation.persist_remote_report(
                    source_history
                        .as_ref()
                        .context("source history store missing")?,
                    config.request_id,
                )?;
            }
            serde_json::to_value(value)?
        }
        Ok(Ok(Err(error))) => {
            if !config.expect_failure {
                unexpected_failure = Some(format!("independent history query failed: {error:#}"));
            }
            serde_json::json!({"kind": "error", "error": format!("{error:#}")})
        }
        Ok(Err(error)) => {
            anyhow::ensure!(
                config.expect_failure,
                "independent history result channel closed: {error}"
            );
            serde_json::json!({"kind": "error", "error": format!("{error}")})
        }
        Err(error) => {
            anyhow::ensure!(
                config.expect_failure,
                "independent history query timed out: {error}"
            );
            serde_json::json!({"kind": "error", "error": format!("{error}")})
        }
    };
    let _ = stop_tx.send(true);
    let session_result = session.await?;
    let session_error = session_result
        .as_ref()
        .err()
        .map(|error| format!("{error:#}"));
    std::fs::write(
        &config.output,
        serde_json::to_vec_pretty(&serde_json::json!({
            "pid": std::process::id(),
            "role": config.role,
            "requestId": config.request_id,
            "runtimeScope": runtime_scope,
            "outcome": outcome,
            "sessionError": session_error,
        }))?,
    )?;
    runtime.shutdown().await;
    if let Some(error) = unexpected_failure {
        anyhow::bail!(error);
    }
    if !config.expect_failure
        && let Some(error) = session_result.err()
    {
        return Err(error);
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_agent_processes_drive_history_backend_over_authenticated_ws() {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process(std::path::Path::new(&config))
            .await
            .unwrap();
        return;
    }
    use crate::fleet::history_query::backend_fixture;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let (root_guard, url, relay, _broker, server) = start_server(true).await;
    enroll(&relay, "a");
    enroll(&relay, "b");
    let request_id = Uuid::new_v4();
    let source_config_path = root.join("independent-history-source.json");
    let target_config_path = root.join("independent-history-target.json");
    let source_output = root.join("independent-history-source.result.json");
    let target_output = root.join("independent-history-target.result.json");
    let source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: url.clone(),
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id,
        output: source_output.clone(),
        role: "source".into(),
        expect_failure: false,
        startup_delay_ms: 1_000,
    };
    let target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        token: token("b"),
        output: target_output.clone(),
        role: "target".into(),
        startup_delay_ms: 0,
        ..source_config.clone()
    };
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_config_path,
        serde_json::to_vec_pretty(&target_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name = "relay::setup_control::tests::independent_agent_processes_drive_history_backend_over_authenticated_ws";
    let mut source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &source_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &target_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let source_pid = source.id().unwrap();
    let target_pid = target.id().unwrap();
    let (source_status, target_status) = tokio::join!(source.wait(), target.wait());
    assert!(source_status.unwrap().success(), "source child failed");
    assert!(target_status.unwrap().success(), "target child failed");
    let source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&source_output).unwrap()).unwrap();
    let target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&target_output).unwrap()).unwrap();
    assert_eq!(source_result["role"], "source");
    assert_eq!(target_result["role"], "target");
    assert!(
        source_result["pid"]
            .as_u64()
            .is_some_and(|pid| pid != u64::from(std::process::id()))
    );
    assert!(
        target_result["pid"]
            .as_u64()
            .is_some_and(|pid| pid != u64::from(std::process::id()))
    );
    assert_eq!(source_result["outcome"]["kind"], "sourceObservation");
    assert_eq!(
        source_result["outcome"]["value"]["observationScope"],
        "authenticatedTargetHistoryAtQuery"
    );
    assert_eq!(
        source_result["outcome"]["value"]["remoteAckDelivery"],
        "unknown"
    );
    assert_eq!(
        source_result["outcome"]["value"]["result"]["outcome"],
        "targetHistory"
    );
    assert_eq!(
        source_result["outcome"]["value"]["result"]["value"]["receipt"],
        serde_json::to_value(&fixture.receipt).unwrap()
    );
    assert_eq!(target_result["outcome"]["kind"], "targetReplyWritten");
    assert_ne!(
        fs::read(&fixture.source_db).unwrap(),
        source_db_before,
        "successful source observation must persist its report"
    );
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "INDEPENDENT_HISTORY_PROCESSES source_pid={} target_pid={} source_scope={} target_receipt={} remote_ack_delivery=unknown",
        source_pid,
        target_pid,
        source_result["outcome"]["value"]["observationScope"],
        source_result["outcome"]["value"]["result"]["value"]["receipt"]["receiptId"]
    );
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
}

#[cfg(feature = "fleet-core")]
#[ignore]
#[test]
fn export_external_cli_history_fixture() {
    use crate::fleet::{history_query::backend_fixture, identity::EndpointSlot};
    use std::{env, fs};

    let relay_url = env::var("FERROC_HISTORY_EXTERNAL_RELAY")
        .expect("FERROC_HISTORY_EXTERNAL_RELAY is required");
    let fixture = backend_fixture(b"abc");
    fixture
        .ia
        .set_peer_endpoint("b", EndpointSlot::Primary, &relay_url, &fixture.bf)
        .unwrap();
    fixture
        .ib
        .set_peer_endpoint("a", EndpointSlot::Primary, &relay_url, &fixture.af)
        .unwrap();
    let root = fixture._temp.path().to_path_buf();
    let round_id = Uuid::new_v4();
    let request_id = Uuid::new_v4();
    let source_session = Uuid::new_v4();
    let target_session = Uuid::new_v4();
    let authorization_id = Uuid::new_v4();
    let key_epoch = Uuid::new_v4();
    let round = |role: &str| {
        json!({
            "id": round_id,
            "role": role,
            "job": serde_json::to_value(&fixture.job).unwrap(),
            "sourceSession": source_session,
            "targetSession": target_session,
            "chunkBytes": 65536,
            "leaseMs": 300000,
            "issuedAtMs": fixture.job.deadline_ms - 7_300_000,
            "authorizationId": authorization_id,
            "keyEpoch": key_epoch
        })
    };
    let config = |device: &str,
                  peer: &str,
                  fingerprint: &str,
                  role: &str,
                  database: &std::path::Path| {
        let mut value = json!({
            "version": 2,
            "identityStore": root.join(format!("identity-{device}")),
            "fleet": fixture.job.fleet_id,
            "device": device,
            "protection": {"kind": "suppliedKeyEnv", "name": format!("FERROC_HISTORY_CLI_WRAP_{}", device.to_uppercase())},
            "peer": {"device": peer, "fingerprint": fingerprint, "slot": "primary", "profile": "singleOwner"},
            "rounds": [round(role)]
        });
        value["history"] = if role == "source" {
            json!({"roundId": round_id, "requestId": request_id, "sourceTaskDb": database})
        } else {
            json!({"roundId": round_id, "requestId": request_id, "targetDb": database})
        };
        value
    };
    fs::write(
        root.join("history-cli-source.json"),
        serde_json::to_vec_pretty(&config(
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
        root.join("history-cli-target.json"),
        serde_json::to_vec_pretty(&config(
            "b",
            "a",
            &fixture.af.hex(),
            "target",
            &fixture.target_db,
        ))
        .unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("history-cli-manifest.json"),
        serde_json::to_vec_pretty(&json!({
            "root": root,
            "sourceDb": fixture.source_db.clone(),
            "targetDb": fixture.target_db.clone(),
            "destination": fixture.job.destination_path.clone(),
            "job": fixture.job.clone(),
            "receipt": fixture.receipt.clone(),
            "roundId": round_id,
            "requestId": request_id,
            "sourceFingerprint": fixture.af.hex(),
            "targetFingerprint": fixture.bf.hex(),
            "sourceWrapEnv": "FERROC_HISTORY_CLI_WRAP_A",
            "targetWrapEnv": "FERROC_HISTORY_CLI_WRAP_B"
        }))
        .unwrap(),
    )
    .unwrap();
    println!(
        "EXTERNAL_HISTORY_FIXTURE root={} round_id={} request_id={}",
        root.display(),
        round_id,
        request_id
    );
    std::mem::forget(fixture);
}

#[cfg(feature = "fleet-core")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_history_retry_reprovisions_both_roles_after_transport_loss() {
    use crate::{
        config::Policy,
        fleet::{
            history_query::{
                HistoryQueryPeer, HistorySource, HistoryTaskSelector, backend_fixture,
            },
            identity::EndpointSlot,
            journal::RemoteAckDelivery,
            source_task_journal::SourceTaskJournal,
        },
        runtime::Runtime,
        transport::{HistoryRetryApproval, run_history_v2_with_retry},
    };
    use std::{
        fs,
        sync::{Arc, Mutex},
    };
    use tokio::sync::Barrier;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let (root_guard, url, relay, _broker, server) = start_server(true).await;
    enroll(&relay, "a");
    enroll(&relay, "b");
    fixture
        .ia
        .set_peer_endpoint("b", EndpointSlot::Primary, &url, &fixture.bf)
        .unwrap();
    fixture
        .ib
        .set_peer_endpoint("a", EndpointSlot::Primary, &url, &fixture.af)
        .unwrap();
    let source_before = fs::read(&fixture.source_db).unwrap();
    let target_before = fs::read(&fixture.target_db).unwrap();
    let target_file_before = fs::read(&fixture.job.destination_path).unwrap();
    let request_ids = [Uuid::new_v4(), Uuid::new_v4()];
    let barriers = [Arc::new(Barrier::new(2)), Arc::new(Barrier::new(2))];
    let source_scopes = Arc::new(Mutex::new(Vec::new()));
    let target_scopes = Arc::new(Mutex::new(Vec::new()));
    let source_policy = Policy::new(vec![root.clone()], false).unwrap();
    let target_policy = Policy::new(vec![root.clone()], false).unwrap();
    let source_creds = crate::transport::Credentials {
        relay_url: url.clone(),
        device_id: "a".into(),
        device_token: token("a"),
        name: "native-retry-source".into(),
        paired_at: "test".into(),
    };
    let target_creds = crate::transport::Credentials {
        relay_url: url.clone(),
        device_id: "b".into(),
        device_token: token("b"),
        name: "native-retry-target".into(),
        paired_at: "test".into(),
    };
    relay
        .drop_next_history_result_socket
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let ready = relay.history_result_ready_for_test();

    let source_fixture = fixture.ia.clone();
    let target_fixture = fixture.ib.clone();
    let source_db = fixture.source_db.clone();
    let target_db = fixture.target_db.clone();
    let job = fixture.job.clone();
    let task = fixture.task;
    let source_scopes_for_factory = source_scopes.clone();
    let source_job = job.clone();
    let source_relay = relay.clone();
    let source_barriers = barriers.clone();
    let source_factory = {
        let peer_fingerprint = fixture.bf.clone();
        let mut index = 0usize;
        move |runtime: Arc<Runtime>, _id| {
            let identity = source_fixture.clone();
            let database = source_db.clone();
            let job = source_job.clone();
            let fingerprint = peer_fingerprint.clone();
            let barrier = source_barriers[index].clone();
            let scopes = source_scopes_for_factory.clone();
            let relay = source_relay.clone();
            index += 1;
            async move {
                let scope = runtime.open_fleet_history_queries(
                    identity,
                    HistoryQueryPeer {
                        device: "b".into(),
                        fingerprint,
                        slot: EndpointSlot::Primary,
                    },
                )?;
                let scope_id = scope.scope();
                scopes.lock().unwrap().push(scope_id);
                let approval = scope.approve_source(
                    job,
                    HistoryTaskSelector::Task(task),
                    HistorySource::Existing(&database),
                )?;
                let journal = Arc::new(SourceTaskJournal::open(&database)?);
                barrier.wait().await;
                await_requery_history_target(&relay).await;
                Ok(HistoryRetryApproval::Source {
                    scope,
                    approval,
                    journal,
                })
            }
        }
    };
    let target_scopes_for_factory = target_scopes.clone();
    let target_job = job.clone();
    let target_barriers = barriers.clone();
    let target_factory = {
        let peer_fingerprint = fixture.af.clone();
        let mut index = 0usize;
        move |runtime: Arc<Runtime>, _id| {
            let identity = target_fixture.clone();
            let database = target_db.clone();
            let job = target_job.clone();
            let fingerprint = peer_fingerprint.clone();
            let barrier = target_barriers[index].clone();
            let scopes = target_scopes_for_factory.clone();
            index += 1;
            async move {
                let scope = runtime.open_fleet_history_queries(
                    identity,
                    HistoryQueryPeer {
                        device: "a".into(),
                        fingerprint,
                        slot: EndpointSlot::Primary,
                    },
                )?;
                scopes.lock().unwrap().push(scope.scope());
                let approval = scope.approve_target_history(job, &database)?;
                barrier.wait().await;
                Ok(HistoryRetryApproval::Target { scope, approval })
            }
        }
    };
    let source_task = tokio::spawn(async move {
        run_history_v2_with_retry(
            &source_policy,
            &source_creds,
            &request_ids,
            Duration::from_secs(45),
            source_factory,
        )
        .await
    });
    let target_task = tokio::spawn(async move {
        run_history_v2_with_retry(
            &target_policy,
            &target_creds,
            &request_ids,
            Duration::from_secs(45),
            target_factory,
        )
        .await
    });
    timeout(Duration::from_secs(10), ready.notified())
        .await
        .expect("first retry result did not reach relay delivery gate");
    relay.drop_connection_for_test("b");
    let (source_result, target_result) = tokio::join!(source_task, target_task);
    let source_result = source_result.unwrap();
    let target_result = target_result.unwrap();
    assert!(
        source_result.is_ok(),
        "source retry failed: {source_result:?}"
    );
    assert!(
        target_result.is_ok(),
        "target retry failed: {target_result:?}"
    );
    let source_scopes = source_scopes.lock().unwrap().clone();
    let target_scopes = target_scopes.lock().unwrap().clone();
    assert_eq!(source_scopes.len(), 2);
    assert_eq!(target_scopes.len(), 2);
    assert_eq!(
        source_scopes
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        2
    );
    assert_eq!(
        target_scopes
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        2
    );
    let journal = SourceTaskJournal::open(&fixture.source_db).unwrap();
    assert!(
        journal
            .get_remote_history_report(request_ids[0])
            .unwrap()
            .is_none()
    );
    let report = journal
        .get_remote_history_report(request_ids[1])
        .unwrap()
        .expect("second explicitly approved attempt must persist a report");
    assert_eq!(report.target_history.receipt(), Some(&fixture.receipt));
    assert_eq!(
        report.target_history.remote_ack_delivery(),
        RemoteAckDelivery::Unknown
    );
    assert_eq!(report.job_digest, fixture.job.digest().unwrap());
    assert_eq!(report.source_scope, source_scopes[1]);
    assert_eq!(report.target_scope, target_scopes[1]);
    assert_ne!(report.request_id, report.wire_request_id);
    assert_ne!(fs::read(&fixture.source_db).unwrap(), source_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_file_before
    );
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
}

#[cfg(feature = "fleet-core")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_history_retry_explicit_stop_drains_active_owners_without_successor() {
    use crate::{
        config::Policy,
        fleet::{
            history_query::{
                HistoryQueryPeer, HistorySource, HistoryTaskSelector, backend_fixture,
            },
            identity::EndpointSlot,
            source_task_journal::SourceTaskJournal,
        },
        runtime::Runtime,
        transport::{HistoryRetryApproval, run_history_v2_with_retry_until},
    };
    use std::{
        fs,
        sync::{Arc, Mutex},
    };
    use tokio::sync::Barrier;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let (root_guard, url, relay, _broker, server) = start_server(true).await;
    enroll(&relay, "a");
    enroll(&relay, "b");
    fixture
        .ia
        .set_peer_endpoint("b", EndpointSlot::Primary, &url, &fixture.bf)
        .unwrap();
    fixture
        .ib
        .set_peer_endpoint("a", EndpointSlot::Primary, &url, &fixture.af)
        .unwrap();
    let source_before = fs::read(&fixture.source_db).unwrap();
    let target_before = fs::read(&fixture.target_db).unwrap();
    let target_file_before = fs::read(&fixture.job.destination_path).unwrap();
    let request_ids = [Uuid::new_v4(), Uuid::new_v4()];
    let barriers = [Arc::new(Barrier::new(2)), Arc::new(Barrier::new(2))];
    let source_scopes = Arc::new(Mutex::new(Vec::new()));
    let target_scopes = Arc::new(Mutex::new(Vec::new()));
    let source_policy = Policy::new(vec![root.clone()], false).unwrap();
    let target_policy = Policy::new(vec![root.clone()], false).unwrap();
    let source_creds = crate::transport::Credentials {
        relay_url: url.clone(),
        device_id: "a".into(),
        device_token: token("a"),
        name: "native-retry-source".into(),
        paired_at: "test".into(),
    };
    let target_creds = crate::transport::Credentials {
        relay_url: url.clone(),
        device_id: "b".into(),
        device_token: token("b"),
        name: "native-retry-target".into(),
        paired_at: "test".into(),
    };
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_before);
    let old_rows_before = source_legacy_rows(&fixture.source_db);
    // Test-only pre-write hold: no ciphertext result can reach the source
    // while the caller explicitly stops both live local session owners.
    // Product 5-second socket budgets are unchanged.
    let held_result = relay.hold_next_history_result_for_test();
    let ready = relay.history_result_ready_for_test();

    let source_fixture = fixture.ia.clone();
    let target_fixture = fixture.ib.clone();
    let source_db = fixture.source_db.clone();
    let target_db = fixture.target_db.clone();
    let job = fixture.job.clone();
    let task = fixture.task;
    let source_scopes_for_factory = source_scopes.clone();
    let source_job = job.clone();
    let source_relay = relay.clone();
    let source_barriers = barriers.clone();
    let source_factory = {
        let peer_fingerprint = fixture.bf.clone();
        let mut index = 0usize;
        move |runtime: Arc<Runtime>, _id| {
            let identity = source_fixture.clone();
            let database = source_db.clone();
            let job = source_job.clone();
            let fingerprint = peer_fingerprint.clone();
            let barrier = source_barriers[index].clone();
            let scopes = source_scopes_for_factory.clone();
            let relay = source_relay.clone();
            index += 1;
            async move {
                let scope = runtime.open_fleet_history_queries(
                    identity,
                    HistoryQueryPeer {
                        device: "b".into(),
                        fingerprint,
                        slot: EndpointSlot::Primary,
                    },
                )?;
                let scope_id = scope.scope();
                scopes.lock().unwrap().push(scope_id);
                let approval = scope.approve_source(
                    job,
                    HistoryTaskSelector::Task(task),
                    HistorySource::Existing(&database),
                )?;
                let journal = Arc::new(SourceTaskJournal::open(&database)?);
                barrier.wait().await;
                await_requery_history_target(&relay).await;
                Ok(HistoryRetryApproval::Source {
                    scope,
                    approval,
                    journal,
                })
            }
        }
    };
    let target_scopes_for_factory = target_scopes.clone();
    let target_job = job.clone();
    let target_barriers = barriers.clone();
    let target_factory = {
        let peer_fingerprint = fixture.af.clone();
        let mut index = 0usize;
        move |runtime: Arc<Runtime>, _id| {
            let identity = target_fixture.clone();
            let database = target_db.clone();
            let job = target_job.clone();
            let fingerprint = peer_fingerprint.clone();
            let barrier = target_barriers[index].clone();
            let scopes = target_scopes_for_factory.clone();
            index += 1;
            async move {
                let scope = runtime.open_fleet_history_queries(
                    identity,
                    HistoryQueryPeer {
                        device: "a".into(),
                        fingerprint,
                        slot: EndpointSlot::Primary,
                    },
                )?;
                scopes.lock().unwrap().push(scope.scope());
                let approval = scope.approve_target_history(job, &database)?;
                barrier.wait().await;
                Ok(HistoryRetryApproval::Target { scope, approval })
            }
        }
    };
    let (source_stop, source_stop_rx) = tokio::sync::watch::channel(false);
    let (target_stop, target_stop_rx) = tokio::sync::watch::channel(false);
    let source_task = tokio::spawn(async move {
        run_history_v2_with_retry_until(
            &source_policy,
            &source_creds,
            &request_ids,
            Duration::from_secs(45),
            source_factory,
            source_stop_rx,
        )
        .await
    });
    let target_task = tokio::spawn(async move {
        run_history_v2_with_retry_until(
            &target_policy,
            &target_creds,
            &request_ids,
            Duration::from_secs(45),
            target_factory,
            target_stop_rx,
        )
        .await
    });
    timeout(Duration::from_secs(10), ready.notified())
        .await
        .expect("first retry result did not reach relay delivery gate");
    source_stop.send(true).unwrap();
    target_stop.send(true).unwrap();
    let (source_result, target_result) = timeout(Duration::from_secs(10), async {
        tokio::join!(source_task, target_task)
    })
    .await
    .expect("explicit stop did not drain both active retry owners");
    let source_result = source_result.unwrap();
    let target_result = target_result.unwrap();
    assert_eq!(
        source_result.unwrap_err().to_string(),
        "history retry cancelled"
    );
    assert_eq!(
        target_result.unwrap_err().to_string(),
        "history retry cancelled"
    );
    assert_eq!(
        source_scopes.lock().unwrap().len(),
        1,
        "stop must not ask for a successor"
    );
    assert_eq!(
        target_scopes.lock().unwrap().len(),
        1,
        "stop must not ask for a successor"
    );
    // Reacquiring the actual source journal fence proves the cancelled attempt
    // released its original owner before the runner returned.
    let journal = SourceTaskJournal::open(&fixture.source_db).unwrap();
    for id in request_ids {
        assert!(journal.get_remote_history_report(id).unwrap().is_none());
    }
    drop(journal);
    assert_eq!(source_legacy_rows(&fixture.source_db), old_rows_before);
    assert_source_used_ids(&fixture.source_db, &request_ids[..1]);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_file_before
    );
    println!(
        "NATIVE_HISTORY_RETRY_STOP source_scopes=1 target_scopes=1 source_fence_reopened=true report_count=0 target_unchanged=true successor=false"
    );
    held_result.notify_one();
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_history_retry_rejects_successor_drift_and_terminal_failures() {
    use crate::{
        config::Policy,
        fleet::{
            history_query::{HistoryQueryPeer, backend_fixture},
            identity::{EndpointSlot, IdentityStore, PeerApproval, Protection},
            source_task_journal::SourceTaskJournal,
        },
        transport::{Credentials, HistoryRetryApproval, run_history_v2_with_retry},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Case {
        Job,
        Role,
        Endpoint,
        CredentialClose,
        Budget,
        PeerKey,
    }

    let fixture = backend_fixture(b"abc");
    let (root, url, relay, _, server) = start_server(true).await;
    enroll(&relay, "b");
    let dir = fixture._temp.path();
    let policy = Policy::new(vec![dir.to_path_buf()], false).unwrap();
    fixture
        .ib
        .set_peer_endpoint("a", EndpointSlot::Primary, &url, &fixture.af)
        .unwrap();
    let replacement = IdentityStore::create(
        &dir.join("replacement-identity-a"),
        Protection::supplied_key(zeroize::Zeroizing::new([0x61; 32])).unwrap(),
        fixture.job.fleet_id,
        "a",
    )
    .unwrap();
    let replacement_key = replacement.create_identity().unwrap().public();
    let replacement_fingerprint = replacement.local_fingerprint().unwrap();
    let paths = [
        &fixture.source_db,
        &fixture.target_db,
        std::path::Path::new(&fixture.job.destination_path),
    ];
    let before = paths.map(|p| std::fs::read(p).unwrap());

    for (case, expected, calls) in [
        (
            Case::Job,
            "history retry cannot change role, job, identity or endpoint",
            2,
        ),
        (
            Case::Role,
            "history approval belongs to another scope/role",
            2,
        ),
        (
            Case::Endpoint,
            "history retry credential/endpoint mismatch",
            2,
        ),
        (
            Case::CredentialClose,
            "history retry relay refused credentials or closed fatally",
            1,
        ),
        (Case::Budget, "history retry budget expired", 1),
        // Rotation is last because the fixture replaces its enrolled peer.
        (
            Case::PeerKey,
            "history retry cannot change role, job, identity or endpoint",
            2,
        ),
    ] {
        let counter = AtomicUsize::new(0);
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        let creds = Credentials {
            relay_url: url.clone(),
            device_id: "b".into(),
            device_token: token("b"),
            name: "retry-negative-target".into(),
            paired_at: "test".into(),
        };
        let budget = Duration::from_secs(if case == Case::Budget { 3 } else { 12 });
        let start = std::time::Instant::now();
        let approved_at = std::cell::Cell::new(None);
        let negotiated_at = std::cell::Cell::new(None);
        let fault_requested_at = std::cell::Cell::new(None);
        let running = run_history_v2_with_retry(&policy, &creds, &ids, budget, |runtime, id| {
            let approved_at = &approved_at;
            let index = counter.fetch_add(1, Ordering::SeqCst);
            let fixture = &fixture;
            let url = &url;
            let replacement_fingerprint = &replacement_fingerprint;
            async move {
                assert_eq!(id, ids[index]);
                let mut job = fixture.job.clone();
                let mut pin = fixture.af.clone();
                if index == 1 {
                    match case {
                        Case::Job => job.idempotency_key.push_str("-different"),
                        Case::Endpoint => {
                            fixture.ib.set_peer_endpoint(
                                "a",
                                EndpointSlot::Primary,
                                "https://other.example",
                                &pin,
                            )?;
                        }
                        Case::PeerKey => {
                            fixture
                                .ib
                                .clear_peer_endpoint("a", EndpointSlot::Primary, &pin)?;
                            fixture.ib.revoke_peer("a", &pin)?;
                            pin = replacement_fingerprint.clone();
                            fixture.ib.enroll_peer(
                                PeerApproval::verify(job.fleet_id, "a", replacement_key, &pin)?,
                                "replacement-a",
                                1,
                            )?;
                            fixture
                                .ib
                                .set_peer_endpoint("a", EndpointSlot::Primary, url, &pin)?;
                        }
                        _ => {}
                    }
                }
                let scope = runtime.open_fleet_history_queries(
                    fixture.ib.clone(),
                    HistoryQueryPeer {
                        device: "a".into(),
                        fingerprint: pin,
                        slot: EndpointSlot::Primary,
                    },
                )?;
                let approval = scope.approve_target_history(job, &fixture.target_db)?;
                approved_at.set(Some(start.elapsed()));
                if index == 1 && case == Case::Role {
                    // A target approval must not be usable as a source approval.
                    return Ok(HistoryRetryApproval::Source {
                        scope,
                        approval,
                        journal: Arc::new(SourceTaskJournal::open(&fixture.source_db)?),
                    });
                }
                Ok(HistoryRetryApproval::Target { scope, approval })
            }
        });
        let driver = async {
            await_requery_history_target(&relay).await;
            negotiated_at.set(Some(start.elapsed()));
            match case {
                Case::Budget => {}
                Case::CredentialClose => relay.disconnect("b"),
                _ => relay.drop_connection_for_test("b"),
            }
            if case != Case::Budget {
                fault_requested_at.set(Some(start.elapsed()));
            }
        };
        let observed = timeout(Duration::from_secs(15), async {
            tokio::join!(running, driver)
        })
        .await;
        eprintln!(
            "HISTORY_RETRY_DIAG case={case:?} budget_ms={} approved_at={:?} negotiated_at={:?} fault_requested_at={:?} total_ms={} outer_ok={}",
            budget.as_millis(),
            approved_at.get(),
            negotiated_at.get(),
            fault_requested_at.get(),
            start.elapsed().as_millis(),
            observed.is_ok()
        );
        let (result, ()) = observed.unwrap_or_else(|_| panic!("{case:?} did not terminate"));
        let error = result.expect_err("retry negative unexpectedly completed");
        assert_eq!(error.to_string(), expected, "{case:?}");
        assert_eq!(counter.load(Ordering::SeqCst), calls, "{case:?}");
        offline(&relay).await;
        assert_eq!(paths.map(|p| std::fs::read(p).unwrap()), before, "{case:?}");
        if case == Case::Endpoint {
            fixture
                .ib
                .set_peer_endpoint("a", EndpointSlot::Primary, &url, &fixture.af)
                .unwrap();
        }
        println!("HISTORY_RETRY_REFUSED case={case:?} approvals={calls} reason={expected}");
    }
    server.abort();
    let _ = server.await;
    drop(root);
}

#[cfg(feature = "fleet-core")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_agents_load_history_config_and_complete_query() {
    real_cli_history_query(HistoryCliCase::V1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_v2_target_verifies_source_acceptance() {
    real_cli_history_query(HistoryCliCase::V2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_v2_explicit_requery_after_disconnect() {
    real_cli_history_query(HistoryCliCase::V2Requery).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_reused_request_after_lost_result_is_refused_before_connecting() {
    real_cli_history_query(HistoryCliCase::V2ReusedRequest).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_rejects_mixed_transfer_before_connecting() {
    real_cli_history_query(HistoryCliCase::Mixed).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_queries_expired_original_job_without_data_lease() {
    real_cli_history_query(HistoryCliCase::ExpiredHistory).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_expired_setup_still_rejects_before_setup_admission() {
    real_cli_history_query(HistoryCliCase::ExpiredSetup).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_v2_explicit_retry_reprovisions_after_socket_loss() {
    real_cli_history_query(HistoryCliCase::V2Retry).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_retry_rejects_once_before_connecting() {
    real_cli_history_query(HistoryCliCase::RetryOnce).await;
}
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_retry_sigint_drains_active_runtime_without_successor() {
    real_cli_history_query(HistoryCliCase::RetryCancel).await;
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryCliCase {
    V1,
    V2,
    V2Requery,
    V2ReusedRequest,
    V2Retry,
    RetryOnce,
    #[cfg(unix)]
    RetryCancel,
    Mixed,
    ExpiredHistory,
    ExpiredSetup,
    McpMode,
}

fn source_legacy_rows(path: &std::path::Path) -> [Vec<Vec<rusqlite::types::Value>>; 3] {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    [
        "ferroc_source_tasks_v1",
        "ferroc_source_recoveries_v1",
        "ferroc_source_remote_history_v1",
    ]
    .map(|table| {
        let mut query = db
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
            .unwrap();
        let columns = query.column_count();
        query
            .query_map([], |row| {
                (0..columns)
                    .map(|i| row.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    })
}
fn assert_source_used_ids(path: &std::path::Path, ids: &[Uuid]) {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let mut query = db
        .prepare("SELECT request_id FROM ferroc_source_history_requests_v1 ORDER BY request_id")
        .unwrap();
    let actual: Vec<Vec<u8>> = query
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut expected: Vec<Vec<u8>> = ids.iter().map(|id| id.as_bytes().to_vec()).collect();
    expected.sort();
    assert_eq!(actual, expected);
}

#[path = "history_cli_fixture.rs"]
mod cli_fixture;

async fn real_cli_history_query(case: HistoryCliCase) {
    let same_request_requery = case == HistoryCliCase::V2ReusedRequest;
    let requery = matches!(
        case,
        HistoryCliCase::V2Requery | HistoryCliCase::V2ReusedRequest
    );
    let mcp_mode = case == HistoryCliCase::McpMode;
    #[cfg(unix)]
    let retry_cancel = case == HistoryCliCase::RetryCancel;
    #[cfg(not(unix))]
    let retry_cancel = false;
    let retry = matches!(
        case,
        HistoryCliCase::V2Retry | HistoryCliCase::RetryOnce | HistoryCliCase::McpMode
    ) || retry_cancel;
    let retry_once = case == HistoryCliCase::RetryOnce;
    let with_acceptance = matches!(
        case,
        HistoryCliCase::V2
            | HistoryCliCase::V2Requery
            | HistoryCliCase::V2ReusedRequest
            | HistoryCliCase::ExpiredHistory
            | HistoryCliCase::V2Retry
            | HistoryCliCase::RetryOnce
            | HistoryCliCase::McpMode
    ) || retry_cancel;
    let mixed = case == HistoryCliCase::Mixed;
    let expired_setup = case == HistoryCliCase::ExpiredSetup;
    let expired = matches!(
        case,
        HistoryCliCase::ExpiredHistory | HistoryCliCase::ExpiredSetup
    );
    use crate::fleet::{
        history_query::{backend_fixture, backend_fixture_with_expired_job},
        identity::EndpointSlot,
        journal::RemoteAckDelivery,
    };
    use std::{fs, process::Stdio};
    use tokio::{process::Command, sync::mpsc};

    let binary = std::env::var_os("FERROC_TEST_BINARY")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let mut directory = std::env::current_exe().ok()?;
            let name = if cfg!(windows) {
                "ferroc.exe"
            } else {
                "ferroc"
            };
            for _ in 0..8 {
                directory = directory.parent()?.to_path_buf();
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            None
        })
        .expect("Cargo test binary path is unavailable")
        .canonicalize()
        .unwrap();
    let fixture = if expired {
        backend_fixture_with_expired_job(b"abc")
    } else {
        backend_fixture(b"abc")
    };
    if expired {
        assert!(
            fixture.job.deadline_ms
                < std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis() as u64
        );
    }
    let root = fixture._temp.path().to_path_buf();
    let job = fixture.job.clone();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let source_rows = || {
        let db = rusqlite::Connection::open_with_flags(
            &fixture.source_db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        [
            "ferroc_source_tasks_v1",
            "ferroc_source_recoveries_v1",
            "ferroc_source_remote_history_v1",
        ]
        .map(|table| {
            let mut query = db
                .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
                .unwrap();
            let columns = query.column_count();
            query
                .query_map([], |row| {
                    (0..columns)
                        .map(|i| row.get::<_, rusqlite::types::Value>(i))
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        })
    };
    let source_rows_before = source_rows();

    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let root_guard = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root_guard.path().join("relay.db"),
        &url,
        "PUBLIC TEST SETUP ADMIN PASSWORD",
    )
    .unwrap();
    fixture
        .ia
        .set_peer_endpoint("b", EndpointSlot::Primary, &url, &fixture.bf)
        .unwrap();
    fixture
        .ib
        .set_peer_endpoint("a", EndpointSlot::Primary, &url, &fixture.af)
        .unwrap();

    let round_id = Uuid::new_v4();
    let request_id = Uuid::new_v4();
    let retry_ids = [request_id, Uuid::new_v4()];
    let source_session = Uuid::new_v4();
    let target_session = Uuid::new_v4();
    let authorization_id = Uuid::new_v4();
    let key_epoch = Uuid::new_v4();
    let round = |role: &str| {
        json!({
            "id": round_id,
            "role": role,
            "job": serde_json::to_value(&job).unwrap(),
            "sourceSession": source_session,
            "targetSession": target_session,
            "chunkBytes": 65536,
            "leaseMs": 60000,
            "issuedAtMs": if expired {100} else {job.deadline_ms - 110_000},
            "authorizationId": authorization_id,
            "keyEpoch": key_epoch
        })
    };
    let config = |device: &str,
                  peer: &str,
                  fingerprint: &str,
                  role: &str,
                  database: &std::path::Path| {
        let mut value = json!({
            "version": 2,
            "identityStore": root.join(format!("identity-{device}")),
            "fleet": job.fleet_id,
            "device": device,
            "protection": {"kind": "suppliedKeyEnv", "name": format!("FERROC_HISTORY_CLI_WRAP_{}", device.to_uppercase())},
            "peer": {"device": peer, "fingerprint": fingerprint, "slot": "primary", "profile": "singleOwner"},
            "rounds": [round(role)],
        });
        value["history"] = if role == "source" {
            json!({"roundId": round_id, "requestId": request_id, "sourceTaskDb": database})
        } else {
            json!({"roundId": round_id, "requestId": request_id, "targetDb": database})
        };
        if with_acceptance {
            value["history"]["consumptionProof"] = json!(true);
        }
        if retry {
            value["history"]["retry"] = json!({"requestIds":retry_ids,"budgetMs":45000});
        }
        if mcp_mode {
            value["history"]["mcp"] = json!(true);
        }
        if expired_setup {
            value.as_object_mut().unwrap().remove("history");
        }
        if mixed && role == "source" {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64;
            value["rounds"][0]["issuedAtMs"] = json!(now - 1000);
            value["leaseAuthority"] = json!({"kind":"singleOwnerSystemClock","uncertaintyMs":1});
            value["dataRoutes"] = json!(true);
            value["transfer"] = json!({"windowChunks":2,"mcp":true});
        }
        value
    };
    let source_config_path = root.join("history-cli-source.json");
    let target_config_path = root.join("history-cli-target.json");
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&config(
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
        &target_config_path,
        serde_json::to_vec_pretty(&config(
            "b",
            "a",
            &fixture.af.hex(),
            "target",
            &fixture.target_db,
        ))
        .unwrap(),
    )
    .unwrap();

    let wrap_a = "41".repeat(32);
    let wrap_b = "42".repeat(32);
    let spawn_from =
        |image: &std::path::Path, device: &str, config: &std::path::Path, wrap: &str| {
            let child = Command::new(image)
                .args(["--allow-dir", root.to_str().unwrap()])
                .args((!mixed && !expired_setup).then_some("--no-transfers"))
                .args([
                    "agent",
                    "--relay",
                    &url,
                    "--token",
                    &token(device),
                    "--device-id",
                    device,
                    "--home",
                    root.join(format!("cli-home-{device}")).to_str().unwrap(),
                    "--fleet-setup",
                    config.to_str().unwrap(),
                ])
                .args((!requery && (!retry || retry_once)).then_some("--once"))
                .env(
                    format!("FERROC_HISTORY_CLI_WRAP_{}", device.to_uppercase()),
                    wrap,
                )
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            cli_fixture::ObservedCli::new(child)
        };
    let spawn = |device: &str, config: &std::path::Path, wrap: &str| {
        spawn_from(&binary, device, config, wrap)
    };

    if mixed || retry_once || mcp_mode {
        let mut child = spawn("a", &source_config_path, &wrap_a);
        let outcome = timeout(Duration::from_secs(12), async {
            tokio::select! {
                biased;
                connection = listener.accept() => {
                    drop(connection.unwrap());
                    None
                }
                status = child.wait() => Some(status.unwrap()),
            }
        })
        .await;
        match outcome {
            Ok(Some(status)) => assert!(!status.success()),
            Ok(None) => {
                let diagnostic = child
                    .stop_for_diagnostic("unexpected TCP before refusal")
                    .await;
                panic!(
                    "mixed config opened a TCP connection before refusing; CLI_DIAGNOSTIC={diagnostic}"
                );
            }
            Err(error) => {
                let diagnostic = child.stop_for_diagnostic("pre-network refusal").await;
                panic!(
                    "mixed config did not exit before the deadline: {error}; CLI_DIAGNOSTIC={diagnostic}"
                );
            }
        }
        let output = child.wait_with_output().await.unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains(if mcp_mode {
                "history MCP mode requires the configured GUI local HTTP MCP host"
            } else if retry_once {
                "--once cannot be combined with a history retry plan"
            } else {
                "history-only configuration cannot enable DATA routes or transfer"
            }),
            "{error}"
        );
        assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
        assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
        assert_eq!(
            fs::read(&fixture.job.destination_path).unwrap(),
            target_before
        );
        return;
    }

    enroll(&relay, "a");
    enroll(&relay, "b");
    let retry_connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let retry_initial_target = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let router = relay.clone().router_with_history();
    let router = if retry || same_request_requery {
        let observed_connections = retry_connections.clone();
        let initial_target = retry_initial_target.clone();
        let observed_relay = relay.clone();
        router.layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let connections = observed_connections.clone();
                let initial_target = initial_target.clone();
                let relay = observed_relay.clone();
                async move {
                    let source_auth = format!("Bearer {}", token("a"));
                    if request.uri().path() == "/ws"
                        && request
                            .headers()
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            == Some(source_auth.as_str())
                    {
                        let index = connections.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if index != 0 && retry {
                            let previous = initial_target
                                .lock()
                                .unwrap()
                                .clone()
                                .expect("original target login not observed");
                            // Fixture scheduling only: independently re-approved target
                            // must already negotiate its new v2 socket before source
                            // attempt two gets a welcome. No production discovery API.
                            timeout(Duration::from_secs(8), async {
                                loop {
                                    let ready =
                                        relay.devices.lock().unwrap().get("b").is_some_and(|d| {
                                            d.history_version == Some(2) && d.generation != previous
                                        });
                                    if ready {
                                        break;
                                    }
                                    tokio::time::sleep(Duration::from_millis(10)).await;
                                }
                            })
                            .await
                            .expect("new target did not independently reconnect");
                        }
                    }
                    next.run(request).await
                }
            },
        ))
    } else {
        router
    };
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    if expired_setup {
        let mut child = spawn("a", &source_config_path, &wrap_a);
        let waited = timeout(Duration::from_secs(12), child.wait_with_output()).await;
        if waited.is_err() {
            let diagnostic = child.stop_for_diagnostic("expired setup refusal").await;
            panic!("expired setup did not terminate: CLI_DIAGNOSTIC={diagnostic}");
        }
        let output = waited.unwrap().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{error}");
        assert!(
            error.contains("local setup time outside fixed grant lease"),
            "{error}"
        );
        assert!(!error.contains("history round completed:"));
        assert!(
            !relay.devices.lock().unwrap().contains_key("a"),
            "expired setup reached agent hello/registration"
        );
        assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
        assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
        assert_eq!(
            fs::read(&fixture.job.destination_path).unwrap(),
            target_before
        );
        server.abort();
        let _ = server.await;
        return;
    }
    let mut setup_only = join(&url, "b", Some(1), false).await;
    let rejected = receive(&mut setup_only).await.unwrap();
    assert_eq!(rejected["code"], "FLEET_SETUP_UNAVAILABLE");
    drop(setup_only);

    let (source_config_path, target_config_path, current_request, first_attempt) = if requery {
        relay.set_history_result_delay_for_test(5_000);
        let mut first_target = spawn("b", &target_config_path, &wrap_b);
        await_requery_history_target(&relay).await;
        let mut first_source = spawn("a", &source_config_path, &wrap_a);
        let pids = [first_source.id().unwrap(), first_target.id().unwrap()];
        timeout(
            Duration::from_secs(8),
            relay.history_result_ready_for_test().notified(),
        )
        .await
        .expect("the stock v2 result did not reach its delivery boundary");
        let generations = {
            let devices = relay.devices.lock().unwrap();
            ["a", "b"].map(|id| {
                let peer = devices.get(id).unwrap();
                assert_eq!(peer.history_version, Some(2));
                peer.generation.clone()
            })
        };
        relay.disconnect("a");
        relay.disconnect("b");
        let (source_exit, target_exit) = timeout(Duration::from_secs(14), async {
            tokio::join!(
                first_source.wait_with_output(),
                first_target.wait_with_output()
            )
        })
        .await
        .expect("history-only stock agents did not exit after disconnect");
        let exits = [source_exit.unwrap(), target_exit.unwrap()];
        for output in &exits {
            let error = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(1), "{error}");
            assert!(
                error.contains("relay") || error.contains("WebSocket"),
                "{error}"
            );
            assert!(
                !error.contains("history round completed:") && !error.contains("reconnecting"),
                "{error}"
            );
        }
        offline(&relay).await;
        let journal =
            crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db).unwrap();
        assert!(
            journal
                .get_remote_history_report(request_id)
                .unwrap()
                .is_none()
        );
        drop(journal);
        assert_eq!(
            source_rows(),
            source_rows_before,
            "admission must not rewrite old task/recovery/report rows"
        );
        {
            let db = rusqlite::Connection::open_with_flags(
                &fixture.source_db,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let version: i64 = db
                .query_row(
                    "SELECT schema_version FROM ferroc_source_task_meta_v1 WHERE id=1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let used: i64 = db
                .query_row(
                    "SELECT count(*) FROM ferroc_source_history_requests_v1 WHERE request_id=?1",
                    [request_id.as_bytes().as_slice()],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!((version, used), (3, 1));
        }
        let committed_source_after_loss = fs::read(&fixture.source_db).unwrap();
        assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
        assert_eq!(
            fs::read(&fixture.job.destination_path).unwrap(),
            target_before
        );
        if same_request_requery
            && let Some(old_binary) = std::env::var_os("FERROC_TEST_OLD_HISTORY_BINARY")
        {
            let before = retry_connections.load(std::sync::atomic::Ordering::SeqCst);
            let unchanged = fs::read(&fixture.source_db).unwrap();
            let mut old = spawn_from(
                std::path::Path::new(&old_binary),
                "a",
                &source_config_path,
                &wrap_a,
            );
            let pid = old.id().unwrap();
            let output = timeout(Duration::from_secs(12), old.wait_with_output())
                .await
                .unwrap()
                .unwrap();
            let error = String::from_utf8_lossy(&output.stderr);
            println!(
                "OLD_SOURCE_NATIVE_OBSERVATION {}",
                old.snapshot("old schema reader after wait")
            );
            assert_eq!(output.status.code(), Some(1), "{error}");
            assert!(
                error.contains("history query requires existing source schema2"),
                "{error}"
            );
            assert_eq!(
                retry_connections.load(std::sync::atomic::Ordering::SeqCst),
                before
            );
            assert_eq!(fs::read(&fixture.source_db).unwrap(), unchanged);
            println!(
                "OLD_SOURCE_SCHEMA_READER pid={pid} exit=1 schema3_refused=true source_db_unchanged=true no_new_ws=true"
            );
        }
        if same_request_requery {
            let before = retry_connections.load(std::sync::atomic::Ordering::SeqCst);
            assert_eq!(before, 1, "exactly one original source connection");
            let mut repeated_source = spawn("a", &source_config_path, &wrap_a);
            let repeated_pid = repeated_source.id().unwrap();
            let output = timeout(Duration::from_secs(12), repeated_source.wait_with_output())
                .await
                .expect("reused request did not refuse or finish within original refusal bound")
                .unwrap();
            let error = String::from_utf8_lossy(&output.stderr);
            let after = retry_connections.load(std::sync::atomic::Ordering::SeqCst);
            let journal =
                crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db)
                    .unwrap();
            assert!(
                journal
                    .get_remote_history_report(request_id)
                    .unwrap()
                    .is_none()
            );
            drop(journal);
            println!(
                "SOURCE_REQUEST_REPLAY old_source_pid={} old_target_pid={} repeated_pid={} request_id={} before_connections={} after_connections={} repeated_exit={:?} report=false stderr={:?}",
                pids[0],
                pids[1],
                repeated_pid,
                request_id,
                before,
                after,
                output.status.code(),
                error
            );
            assert_eq!(
                fs::read(&fixture.source_db).unwrap(),
                committed_source_after_loss,
                "rejected duplicate must not rewrite source DB"
            );
            assert_eq!(source_rows(), source_rows_before);
            assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
            assert_eq!(
                fs::read(&fixture.job.destination_path).unwrap(),
                target_before
            );
            assert_eq!(
                after, before,
                "reused configured requestId established another source WebSocket after process restart"
            );
            assert_eq!(output.status.code(), Some(1));
            assert!(
                error.contains("source history request already used"),
                "{error}"
            );
        }
        relay.set_history_result_delay_for_test(0);

        let fresh_request = Uuid::new_v4();
        let fresh_round = Uuid::new_v4();
        let fresh_fields = [
            "sourceSession",
            "targetSession",
            "authorizationId",
            "keyEpoch",
        ]
        .map(|key| (key, Uuid::new_v4()));
        let fresh_paths =
            ["source", "target"].map(|role| root.join(format!("history-cli-requery-{role}.json")));
        for (previous, next) in [&source_config_path, &target_config_path]
            .into_iter()
            .zip(&fresh_paths)
        {
            let mut approved: Value = serde_json::from_slice(&fs::read(previous).unwrap()).unwrap();
            approved["history"]["roundId"] = json!(fresh_round);
            approved["history"]["requestId"] = json!(fresh_request);
            approved["rounds"][0]["id"] = json!(fresh_round);
            for (key, value) in fresh_fields {
                approved["rounds"][0][key] = json!(value);
            }
            fs::write(next, serde_json::to_vec_pretty(&approved).unwrap()).unwrap();
        }
        let [new_source, new_target] = fresh_paths;
        (
            new_source,
            new_target,
            fresh_request,
            Some((pids, generations, fresh_round)),
        )
    } else {
        (
            source_config_path,
            target_config_path,
            if retry { retry_ids[1] } else { request_id },
            None,
        )
    };

    let mut target = spawn("b", &target_config_path, &wrap_b);
    let negotiation = timeout(Duration::from_secs(8), async {
        loop {
            if relay
                .devices
                .lock()
                .unwrap()
                .get("b")
                .is_some_and(|connected| connected.history_enabled)
            {
                break;
            }
            assert!(
                target.try_wait().unwrap().is_none(),
                "target exited before history negotiation"
            );
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await;
    if let Err(error) = negotiation {
        let diagnostic = target
            .stop_for_diagnostic("target history negotiation")
            .await;
        panic!("target history negotiation deadline: {error}; CLI_DIAGNOSTIC={diagnostic}");
    }
    let retry_ready = relay.history_result_ready_for_test();
    let mut retry_held_result = None;
    if retry {
        *retry_initial_target.lock().unwrap() = Some(
            relay
                .devices
                .lock()
                .unwrap()
                .get("b")
                .unwrap()
                .generation
                .clone(),
        );
        // The first dropped result leaves this hold armed for the successful
        // successor. Capture live negotiation before allowing natural exit.
        retry_held_result = Some(relay.hold_next_history_result_for_test());
        if !retry_cancel {
            relay
                .drop_next_history_result_socket
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let mut source = spawn("a", &source_config_path, &wrap_a);
    let (events_tx, mut events_rx) = mpsc::channel(200);
    let event_overflow = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut event_readers = Vec::new();
    for (role, mut lines) in [
        ("target", target.take_lines()),
        ("source", source.take_lines()),
    ] {
        let events_tx = events_tx.clone();
        let overflow = event_overflow.clone();
        event_readers.push(tokio::spawn(async move {
            while let Some(line) = lines.recv().await {
                if events_tx.try_send((role, line)).is_err() {
                    overflow.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }));
    }
    drop(events_tx);
    let mut retry_negotiated_versions = None;
    if retry {
        timeout(Duration::from_secs(10), retry_ready.notified())
            .await
            .expect("stock retry first result did not reach delivery");
        if retry_cancel {
            #[cfg(unix)]
            {
                assert!(
                    source.try_wait().unwrap().is_none() && target.try_wait().unwrap().is_none()
                );
                let source_pid = source.id().unwrap();
                let target_pid = target.id().unwrap();
                for pid in [source_pid, target_pid] {
                    // SAFETY: these are still-unreaped child handles owned here.
                    assert_eq!(
                        unsafe { libc::kill(libc::pid_t::try_from(pid).unwrap(), libc::SIGINT) },
                        0
                    );
                }
                let (a, b) = timeout(Duration::from_secs(10), async {
                    tokio::join!(source.wait(), target.wait())
                })
                .await
                .expect("stock retry SIGINT did not drain child Runtime");
                assert_eq!(a.unwrap().code(), Some(1));
                assert_eq!(b.unwrap().code(), Some(1));
                source.verify_stderr_complete().await.unwrap();
                target.verify_stderr_complete().await.unwrap();
                let mut messages = Vec::new();
                while let Some(event) = timeout(Duration::from_secs(2), events_rx.recv())
                    .await
                    .expect("stock cancellation stderr did not close")
                {
                    messages.push(event);
                    assert!(messages.len() < 200);
                }
                for reader in event_readers {
                    reader.await.unwrap();
                }
                assert!(
                    !event_overflow.load(std::sync::atomic::Ordering::SeqCst),
                    "CLI diagnostic event capacity exceeded"
                );
                assert!(
                    messages.iter().any(|(role, line)| *role == "source"
                        && line.contains("history retry cancelled")),
                    "{messages:?}"
                );
                assert!(
                    !messages
                        .iter()
                        .any(|(_, line)| line.starts_with("history round completed:")),
                    "{messages:?}"
                );
                let journal =
                    crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db)
                        .unwrap();
                for id in retry_ids {
                    assert!(journal.get_remote_history_report(id).unwrap().is_none());
                }
                drop(journal);
                assert_eq!(
                    retry_connections.load(std::sync::atomic::Ordering::SeqCst),
                    1
                );
                assert_eq!(source_rows(), source_rows_before);
                {
                    let db = rusqlite::Connection::open_with_flags(
                        &fixture.source_db,
                        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                    )
                    .unwrap();
                    let used: Vec<Vec<u8>> = db
                        .prepare("SELECT request_id FROM ferroc_source_history_requests_v1")
                        .unwrap()
                        .query_map([], |r| r.get(0))
                        .unwrap()
                        .collect::<rusqlite::Result<_>>()
                        .unwrap();
                    assert_eq!(
                        used,
                        vec![retry_ids[0].as_bytes().to_vec()],
                        "cancel cannot consume a successor or release first use"
                    );
                }
                assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
                assert_eq!(
                    fs::read(&fixture.job.destination_path).unwrap(),
                    target_before
                );
                retry_held_result.take().unwrap().notify_one();
                offline(&relay).await;
                server.abort();
                let _ = server.await;
                println!(
                    "STOCK_HISTORY_RETRY_SIGINT source_pid={source_pid} target_pid={target_pid} source_exit=1 target_exit=1 source_fence_reopened=true reports=0 source_connections=1 target_unchanged=true"
                );
                return;
            }
            #[cfg(not(unix))]
            unreachable!("SIGINT fixture is Unix-only");
        }
        relay.drop_connection_for_test("b");
        timeout(Duration::from_secs(8), retry_ready.notified())
            .await
            .expect("stock retry successor result did not reach delivery");
        let negotiated = {
            let devices = relay.devices.lock().unwrap();
            ["a", "b"].map(|id| {
                devices
                    .get(id)
                    .map(|peer| (peer.history_version, peer.generation.clone()))
            })
        };
        let negotiated =
            negotiated.map(|peer| peer.expect("retry peer disappeared while its result was held"));
        assert_eq!(negotiated.each_ref().map(|peer| peer.0), [Some(2); 2]);
        let old_target = retry_initial_target.lock().unwrap().clone().unwrap();
        assert_ne!(negotiated[1].1, old_target);
        println!(
            "STOCK_HISTORY_RETRY_NEGOTIATED source_version=2 target_version=2 source_generation={} target_generation={} target_generation_changed=true",
            negotiated[0].1, negotiated[1].1
        );
        retry_negotiated_versions = Some(negotiated.map(|peer| peer.0));
        retry_held_result.take().unwrap().notify_one();
    }
    let mut completed = Vec::new();
    let mut observed = Vec::new();
    while completed.len() < 2 {
        let (role, line) = tokio::time::timeout(Duration::from_secs(30), events_rx.recv())
            .await
            .expect("CLI HistorySession completion deadline")
            .expect("CLI agents exited before reporting history outcome");
        let is_completion = line.starts_with("history round completed:");
        observed.push((role, line.clone()));
        if line == "<stderr-eof>" {
            assert!(
                completed.iter().any(|(done, _)| *done == role),
                "CLI role exited before its own history completion: {observed:?}"
            );
        }
        if is_completion {
            assert!(
                !completed.iter().any(|(done, _)| *done == role),
                "duplicate CLI role completion: {observed:?}"
            );
            completed.push((role, line));
        }
        assert!(
            observed.len() < 200,
            "CLI agents produced too much diagnostic output without completion: {observed:?}"
        );
    }
    assert!(
        !event_overflow.load(std::sync::atomic::Ordering::SeqCst),
        "CLI diagnostic event capacity exceeded"
    );
    let target_line = &completed
        .iter()
        .find(|(role, _)| *role == "target")
        .unwrap()
        .1;
    let expected_target = if with_acceptance {
        "history round completed: target verified source-signed acceptance of this history result (not a DATA CommitAck)"
    } else {
        "history round completed: TargetReplyWritten"
    };
    assert_eq!(target_line, expected_target);
    let expected_version = Some(if with_acceptance { 2 } else { 1 });
    let negotiated_versions = if retry {
        retry_negotiated_versions.expect("retry negotiation was not captured before release")
    } else {
        let connected = {
            let devices = relay.devices.lock().unwrap();
            ["a", "b"].map(|id| devices.get(id).map(|peer| peer.history_version))
        };
        connected
            .map(|peer| peer.expect("ordinary CLI role disconnected before controller shutdown"))
    };
    assert_eq!(negotiated_versions, [expected_version; 2]);
    let source_line = completed
        .iter()
        .find(|(role, _)| *role == "source")
        .map(|(_, line)| line)
        .unwrap();
    assert!(source_line.contains("TargetHistory"));
    assert!(source_line.contains(&fixture.receipt.receipt_id.to_string()));
    assert!(source_line.contains("size: 3"));
    assert!(source_line.contains("remote_ack_delivery: Unknown"));
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    let source_pid = source.id().unwrap();
    let target_pid = target.id().unwrap();
    let new_generations = first_attempt.as_ref().map(|(_, old_generations, _)| {
        let devices = relay.devices.lock().unwrap();
        let fresh = ["a", "b"].map(|id| devices.get(id).unwrap().generation.clone());
        for (old, new) in old_generations.iter().zip(&fresh) {
            assert_ne!(old, new);
        }
        fresh
    });
    let (source_status, target_status) = if retry {
        let (a, b) = timeout(Duration::from_secs(10), async {
            tokio::join!(source.wait(), target.wait())
        })
        .await
        .expect("stock retry did not naturally exit after local query completion");
        let a = a.unwrap();
        let b = b.unwrap();
        assert_eq!(a.code(), Some(0));
        assert_eq!(b.code(), Some(0));
        (a, b)
    } else {
        let _ = source.kill().await;
        let _ = target.kill().await;
        (source.wait().await.unwrap(), target.wait().await.unwrap())
    };
    if retry {
        offline(&relay).await;
    }
    source.verify_stderr_complete().await.unwrap();
    target.verify_stderr_complete().await.unwrap();
    for reader in event_readers {
        reader.await.unwrap();
    }
    assert!(
        !event_overflow.load(std::sync::atomic::Ordering::SeqCst),
        "CLI diagnostic event capacity exceeded"
    );
    let raw_source = rusqlite::Connection::open(&fixture.source_db).unwrap();
    let raw_count: i64 = raw_source
        .query_row(
            "SELECT count(*) FROM ferroc_source_remote_history_v1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let raw_requests: Vec<String> = raw_source
        .prepare("SELECT lower(hex(request_id)) FROM ferroc_source_remote_history_v1")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    drop(raw_source);
    let source_report =
        crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db)
            .unwrap()
            .get_remote_history_report(current_request)
            .unwrap()
            .unwrap_or_else(|| {
                panic!("source remote history report was not persisted; observed={observed:?}; raw_count={raw_count}; raw_requests={raw_requests:?}; request={current_request}")
            });
    assert_eq!(source_report.request_id, current_request);
    if retry {
        assert_eq!(
            retry_connections.load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        let journal =
            crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db).unwrap();
        assert!(
            journal
                .get_remote_history_report(retry_ids[0])
                .unwrap()
                .is_none()
        );
        assert_eq!(current_request, retry_ids[1]);
        assert_eq!(raw_count, 1);
        println!(
            "STOCK_HISTORY_RETRY source_pid={source_pid} target_pid={target_pid} source_connections=2 first_report=false second_report=true source_exit=0 target_exit=0 remote_ack_delivery=unknown"
        );
    }
    if let Some((old_pids, old_generations, fresh_round)) = first_attempt {
        let pids = [old_pids[0], old_pids[1], source_pid, target_pid];
        assert_eq!(
            pids.into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            4
        );
        assert_ne!(request_id, current_request);
        assert_ne!(round_id, fresh_round);
        assert_eq!(raw_count, 1);
        assert_eq!(raw_requests, [current_request.simple().to_string()]);
        assert_ne!(source_report.wire_request_id, current_request);
        assert_ne!(source_report.wire_request_id, request_id);
        assert_ne!(source_report.source_scope, source_report.target_scope);
        assert_eq!(source_report.job_digest, fixture.job.digest().unwrap());
        assert_eq!(
            source_report.target_history.receipt(),
            Some(&fixture.receipt)
        );
        assert_eq!(
            source_report.target_history.remote_ack_delivery(),
            RemoteAckDelivery::Unknown
        );
        println!(
            "STOCK_HISTORY_V2_REQUERY {}",
            json!({
                "pids": pids, "oldGenerations": old_generations,
                "newGenerations": new_generations.unwrap(), "oldExitCodes": [1, 1],
                "oldRound": round_id, "newRound": fresh_round, "oldReport": false,
                "oldRequest": request_id, "newRequest": current_request,
                "wireRequest": source_report.wire_request_id,
                "sourceScope": source_report.source_scope, "targetScope": source_report.target_scope,
                "receipt": fixture.receipt.receipt_id, "originalAck": "unknown"
            })
        );
    }
    assert_eq!(
        source_report.target_history.receipt(),
        Some(&fixture.receipt)
    );
    assert_eq!(
        source_report.target_history.remote_ack_delivery(),
        RemoteAckDelivery::Unknown
    );
    assert_ne!(fs::read(&fixture.source_db).unwrap(), source_db_before);
    println!(
        "CLI_HISTORY_CONFIG source_pid={source_pid} target_pid={target_pid} source_status={source_status} target_status={target_status} events={completed:?}"
    );
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_recipient_unavailable_preserves_local_state() {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process(std::path::Path::new(&config))
            .await
            .unwrap();
        return;
    }
    use crate::fleet::history_query::backend_fixture;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let (root_guard, url, relay, _broker, server) = start_server(true).await;
    enroll(&relay, "a");
    enroll(&relay, "b");
    let source_config_path = root.join("independent-history-unavailable.json");
    let source_output = root.join("independent-history-unavailable.result.json");
    let source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: url,
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id: Uuid::new_v4(),
        output: source_output.clone(),
        role: "source".into(),
        expect_failure: true,
        startup_delay_ms: 0,
    };
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&source_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name = "relay::setup_control::tests::independent_history_recipient_unavailable_preserves_local_state";
    let mut source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &source_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let source_pid = source.id().unwrap();
    assert!(source.wait().await.unwrap().success());
    let source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&source_output).unwrap()).unwrap();
    assert_eq!(source_result["role"], "source");
    assert_eq!(source_result["outcome"]["kind"], "error");
    assert!(
        !source_result["outcome"]["error"]
            .as_str()
            .unwrap()
            .is_empty()
    );
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "INDEPENDENT_HISTORY_UNAVAILABLE source_pid={} error={}",
        source_pid, source_result["outcome"]["error"]
    );
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_target_settles_but_source_loses_final_result() {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process(std::path::Path::new(&config))
            .await
            .unwrap();
        return;
    }
    use crate::fleet::history_query::backend_fixture;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let (root_guard, url, relay, _broker, server) = start_server(true).await;
    relay.set_drop_history_results_for_test(true);
    enroll(&relay, "a");
    enroll(&relay, "b");
    let request_id = Uuid::new_v4();
    let source_config_path = root.join("independent-history-lost-result-source.json");
    let target_config_path = root.join("independent-history-lost-result-target.json");
    let source_output = root.join("independent-history-lost-result-source.result.json");
    let target_output = root.join("independent-history-lost-result-target.result.json");
    let source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: url.clone(),
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id,
        output: source_output.clone(),
        role: "source".into(),
        expect_failure: true,
        startup_delay_ms: 1_000,
    };
    let target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        token: token("b"),
        output: target_output.clone(),
        role: "target".into(),
        expect_failure: false,
        startup_delay_ms: 0,
        ..source_config.clone()
    };
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_config_path,
        serde_json::to_vec_pretty(&target_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name = "relay::setup_control::tests::independent_history_target_settles_but_source_loses_final_result";
    let mut target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &target_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &source_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let target_pid = target.id().unwrap();
    let source_pid = source.id().unwrap();
    let (target_status, source_status) = tokio::join!(target.wait(), source.wait());
    assert!(target_status.unwrap().success(), "target child failed");
    assert!(source_status.unwrap().success(), "source child failed");
    let source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&source_output).unwrap()).unwrap();
    let target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&target_output).unwrap()).unwrap();
    assert_eq!(source_result["role"], "source");
    assert_eq!(target_result["role"], "target");
    assert_eq!(source_result["outcome"]["kind"], "error");
    assert_eq!(target_result["outcome"]["kind"], "targetReplyWritten");
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "INDEPENDENT_HISTORY_LOST_RESULT target_pid={} source_pid={} target_outcome=targetReplyWritten source_error={}",
        target_pid, source_pid, source_result["outcome"]["error"]
    );
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_restart_requires_explicit_requery() {
    independent_history_requery(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_v2_requery_after_disconnect_uses_new_approvals_and_scopes() {
    independent_history_requery(true).await;
}

async fn independent_history_requery(with_acceptance: bool) {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process_with_mode(std::path::Path::new(&config), with_acceptance)
            .await
            .unwrap();
        return;
    }
    use crate::fleet::{history_query::backend_fixture, journal::RemoteAckDelivery};
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let (root_guard, url, relay, _broker, server) = start_server(true).await;
    if with_acceptance {
        relay.set_history_result_delay_for_test(5_000);
    } else {
        relay.set_drop_history_results_for_test(true);
    }
    enroll(&relay, "a");
    enroll(&relay, "b");
    let first_source_config_path = root.join("history-restart-first-source.json");
    let first_target_config_path = root.join("history-restart-first-target.json");
    let first_source_output = root.join("history-restart-first-source.result.json");
    let first_target_output = root.join("history-restart-first-target.result.json");
    let first_source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: url.clone(),
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id: Uuid::new_v4(),
        output: first_source_output.clone(),
        role: "source".into(),
        expect_failure: true,
        startup_delay_ms: 1_000,
    };
    let first_target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        token: token("b"),
        output: first_target_output.clone(),
        role: "target".into(),
        expect_failure: with_acceptance,
        startup_delay_ms: 0,
        ..first_source_config.clone()
    };
    fs::write(
        &first_source_config_path,
        serde_json::to_vec_pretty(&first_source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &first_target_config_path,
        serde_json::to_vec_pretty(&first_target_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name = if with_acceptance {
        "relay::setup_control::tests::independent_history_v2_requery_after_disconnect_uses_new_approvals_and_scopes"
    } else {
        "relay::setup_control::tests::independent_history_restart_requires_explicit_requery"
    };
    let mut first_target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &first_target_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    if with_acceptance {
        await_requery_history_target(&relay).await;
    }
    let mut first_source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &first_source_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let first_target_pid = first_target.id().unwrap();
    let first_source_pid = first_source.id().unwrap();
    if with_acceptance {
        timeout(
            Duration::from_secs(8),
            relay.history_result_ready_for_test().notified(),
        )
        .await
        .expect("the v2 result never reached the delivery boundary");
        {
            let devices = relay.devices.lock().unwrap();
            for id in ["a", "b"] {
                assert_eq!(devices.get(id).unwrap().history_version, Some(2));
            }
        }
        relay.disconnect("a");
        relay.disconnect("b");
    }
    let (first_target_status, first_source_status) = timeout(Duration::from_secs(26), async {
        tokio::join!(first_target.wait(), first_source.wait())
    })
    .await
    .expect("the first history processes did not exit");
    assert!(
        first_target_status.unwrap().success(),
        "first target failed"
    );
    assert!(
        first_source_status.unwrap().success(),
        "first source failed"
    );
    let first_source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&first_source_output).unwrap()).unwrap();
    let first_target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&first_target_output).unwrap()).unwrap();
    assert_eq!(first_source_result["outcome"]["kind"], "error");
    if with_acceptance {
        assert_eq!(first_target_result["outcome"]["kind"], "error");
        for result in [&first_source_result, &first_target_result] {
            let error = result["sessionError"]
                .as_str()
                .expect("disconnect must reach the real session");
            assert!(
                !error.contains("timed out") && !error.contains("deadline"),
                "{error}"
            );
            assert_eq!(result["requestId"], json!(first_source_config.request_id));
        }
    } else {
        assert_eq!(first_target_result["outcome"]["kind"], "targetReplyWritten");
    }
    let first_report =
        crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db)
            .unwrap()
            .get_remote_history_report(first_source_config.request_id)
            .unwrap();
    assert!(
        first_report.is_none(),
        "a lost final result must not create a source remote-history report"
    );
    if with_acceptance {
        assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
        assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
        assert_eq!(
            fs::read(&fixture.job.destination_path).unwrap(),
            target_before
        );
    }

    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
    let (root_guard2, url2, relay2, _broker2, server2) = start_server(true).await;
    enroll(&relay2, "a");
    enroll(&relay2, "b");
    let second_source_config_path = root.join("history-restart-second-source.json");
    let second_target_config_path = root.join("history-restart-second-target.json");
    let second_source_output = root.join("history-restart-second-source.result.json");
    let second_target_output = root.join("history-restart-second-target.result.json");
    let second_source_config = IndependentHistoryProcessConfig {
        relay_url: url2.clone(),
        request_id: Uuid::new_v4(),
        output: second_source_output.clone(),
        expect_failure: false,
        startup_delay_ms: if with_acceptance { 0 } else { 3_000 },
        ..first_source_config.clone()
    };
    let second_target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        relay_url: url2,
        output: second_target_output.clone(),
        role: "target".into(),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        token: token("b"),
        expect_failure: false,
        startup_delay_ms: if with_acceptance { 0 } else { 1_000 },
        ..second_source_config.clone()
    };
    fs::write(
        &second_source_config_path,
        serde_json::to_vec_pretty(&second_source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &second_target_config_path,
        serde_json::to_vec_pretty(&second_target_config).unwrap(),
    )
    .unwrap();
    let mut second_target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &second_target_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    if with_acceptance {
        await_requery_history_target(&relay2).await;
    }
    let mut second_source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &second_source_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let second_target_pid = second_target.id().unwrap();
    let second_source_pid = second_source.id().unwrap();
    let (second_target_status, second_source_status) = timeout(Duration::from_secs(26), async {
        tokio::join!(second_target.wait(), second_source.wait())
    })
    .await
    .expect("the second history processes did not exit");
    assert!(
        second_target_status.unwrap().success(),
        "second target failed: {}",
        fs::read_to_string(&second_target_output).unwrap_or_default()
    );
    assert!(
        second_source_status.unwrap().success(),
        "second source failed: {}",
        fs::read_to_string(&second_source_output).unwrap_or_default()
    );
    let second_source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&second_source_output).unwrap()).unwrap();
    let second_target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&second_target_output).unwrap()).unwrap();
    assert_eq!(second_source_result["outcome"]["kind"], "sourceObservation");
    assert_eq!(
        second_source_result["outcome"]["value"]["remoteAckDelivery"],
        "unknown"
    );
    assert_eq!(
        second_target_result["outcome"]["kind"],
        if with_acceptance {
            "targetVerifiedSourceAcceptance"
        } else {
            "targetReplyWritten"
        }
    );
    let journal =
        crate::fleet::source_task_journal::SourceTaskJournal::open(&fixture.source_db).unwrap();
    let second_report = journal
        .get_remote_history_report(second_source_config.request_id)
        .unwrap()
        .expect("a successful explicit requery must persist its source report");
    if with_acceptance {
        let mut scopes = std::collections::BTreeSet::new();
        let mut pids = std::collections::BTreeSet::new();
        for (result, pid) in [
            (&first_source_result, first_source_pid),
            (&first_target_result, first_target_pid),
            (&second_source_result, second_source_pid),
            (&second_target_result, second_target_pid),
        ] {
            assert_eq!(result["pid"], json!(pid));
            assert!(pids.insert(pid));
            let scope: Uuid = serde_json::from_value(result["runtimeScope"].clone()).unwrap();
            assert!(!scope.is_nil() && scopes.insert(scope));
        }
        assert_eq!(
            second_source_result["runtimeScope"],
            json!(second_report.source_scope)
        );
        assert_eq!(
            second_target_result["runtimeScope"],
            json!(second_report.target_scope)
        );
        assert_eq!(
            second_source_result["requestId"],
            json!(second_report.request_id)
        );
        assert_eq!(
            second_target_result["requestId"],
            json!(second_report.request_id)
        );
        assert_eq!(second_report.job_digest, fixture.job.digest().unwrap());
        assert!(
            journal
                .get_remote_history_report(first_source_config.request_id)
                .unwrap()
                .is_none()
        );
        println!(
            "HISTORY_V2_REQUERY old_request={} new_request={} wire_request={} old_source_scope={} old_target_scope={} new_source_scope={} new_target_scope={} receipt={} original_ack=unknown",
            first_source_config.request_id,
            second_report.request_id,
            second_report.wire_request_id,
            first_source_result["runtimeScope"],
            first_target_result["runtimeScope"],
            second_report.source_scope,
            second_report.target_scope,
            fixture.receipt.receipt_id
        );
    }
    drop(journal);
    assert_eq!(
        second_report.target_history.receipt(),
        Some(&fixture.receipt)
    );
    assert_eq!(
        second_report.target_history.remote_ack_delivery(),
        RemoteAckDelivery::Unknown
    );
    assert_eq!(second_report.request_id, second_source_config.request_id);
    assert_ne!(
        second_report.wire_request_id, second_report.request_id,
        "configured request identity and wire request identity must remain distinct"
    );
    assert_ne!(
        first_source_config.request_id,
        second_source_config.request_id
    );
    assert_ne!(
        fs::read(&fixture.source_db).unwrap(),
        source_db_before,
        "successful explicit requery must persist source-side report"
    );
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "INDEPENDENT_HISTORY_RESTART first_target_pid={} first_source_pid={} second_target_pid={} second_source_pid={} first_source_error={} second_source_scope={} remote_ack_delivery=unknown",
        first_target_pid,
        first_source_pid,
        second_target_pid,
        second_source_pid,
        first_source_result["outcome"]["error"],
        second_source_result["outcome"]["value"]["observationScope"]
    );
    offline(&relay2).await;
    server2.abort();
    let _ = server2.await;
    drop(relay2);
    drop(root_guard2);
}

async fn await_requery_history_target(relay: &Relay) {
    timeout(Duration::from_secs(8), async {
        loop {
            if relay
                .devices
                .lock()
                .unwrap()
                .get("b")
                .is_some_and(|target| target.history_version == Some(2))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("target did not negotiate v2 before source start");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_expired_approval_cannot_be_reactivated() {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process(std::path::Path::new(&config))
            .await
            .unwrap();
        return;
    }
    use crate::fleet::history_query::backend_fixture;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let (root_guard, url, relay, _broker, server) = start_server(true).await;
    enroll(&relay, "a");
    enroll(&relay, "b");
    let source_config_path = root.join("independent-history-expired-source.json");
    let target_config_path = root.join("independent-history-expired-target.json");
    let source_output = root.join("independent-history-expired-source.result.json");
    let target_output = root.join("independent-history-expired-target.result.json");
    let source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: url.clone(),
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id: Uuid::new_v4(),
        output: source_output.clone(),
        role: "source".into(),
        expect_failure: true,
        startup_delay_ms: 31_000,
    };
    let target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        token: token("b"),
        output: target_output.clone(),
        role: "target".into(),
        expect_failure: true,
        startup_delay_ms: 31_000,
        ..source_config.clone()
    };
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_config_path,
        serde_json::to_vec_pretty(&target_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name =
        "relay::setup_control::tests::independent_history_expired_approval_cannot_be_reactivated";
    let mut target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &target_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &source_config_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let target_pid = target.id().unwrap();
    let source_pid = source.id().unwrap();
    let (target_status, source_status) = tokio::join!(target.wait(), source.wait());
    assert!(target_status.unwrap().success(), "expired target failed");
    assert!(source_status.unwrap().success(), "expired source failed");
    let source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&source_output).unwrap()).unwrap();
    let target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&target_output).unwrap()).unwrap();
    assert_eq!(source_result["role"], "source");
    assert_eq!(target_result["role"], "target");
    assert_eq!(source_result["outcome"]["kind"], "error");
    assert_eq!(target_result["outcome"]["kind"], "error");
    assert!(
        source_result["outcome"]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    assert!(
        target_result["outcome"]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "INDEPENDENT_HISTORY_EXPIRED target_pid={} source_pid={} source_result={} target_result={} approval_delay_ms=31000 approval_budget_s=30",
        target_pid, source_pid, source_result, target_result
    );
    offline(&relay).await;
    server.abort();
    let _ = server.await;
    drop(relay);
    drop(root_guard);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_peer_revoke_blocks_preapproved_backend_start() {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process(std::path::Path::new(&config))
            .await
            .unwrap();
        return;
    }
    use crate::fleet::history_query::backend_fixture;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let source_config_path = root.join("independent-history-revoked-source.json");
    let target_config_path = root.join("independent-history-revoked-target.json");
    let source_output = root.join("independent-history-revoked-source.result.json");
    let target_output = root.join("independent-history-revoked-target.result.json");
    let source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: "http://127.0.0.1:1".into(),
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id: Uuid::new_v4(),
        output: source_output.clone(),
        role: "source".into(),
        expect_failure: true,
        startup_delay_ms: 0,
    };
    let target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        token: token("b"),
        output: target_output.clone(),
        role: "target".into(),
        ..source_config.clone()
    };
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_config_path,
        serde_json::to_vec_pretty(&target_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name = "relay::setup_control::tests::independent_history_peer_revoke_blocks_preapproved_backend_start";
    let mut target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &target_config_path)
        .env("FERROC_HISTORY_REVOKE_PEER", "1")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &source_config_path)
        .env("FERROC_HISTORY_REVOKE_PEER", "1")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let target_pid = target.id().unwrap();
    let source_pid = source.id().unwrap();
    let (target_status, source_status) = tokio::join!(target.wait(), source.wait());
    assert!(target_status.unwrap().success(), "revoked target failed");
    assert!(source_status.unwrap().success(), "revoked source failed");
    let source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&source_output).unwrap()).unwrap();
    let target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&target_output).unwrap()).unwrap();
    assert_eq!(source_result["role"], "source");
    assert_eq!(target_result["role"], "target");
    assert_eq!(source_result["outcome"]["kind"], "error");
    assert_eq!(target_result["outcome"]["kind"], "error");
    assert!(
        source_result["outcome"]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    assert!(
        target_result["outcome"]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "INDEPENDENT_HISTORY_REVOKED target_pid={} source_pid={} source_result={} target_result={}",
        target_pid, source_pid, source_result, target_result
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_endpoint_drift_blocks_preapproved_backend_start() {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process(std::path::Path::new(&config))
            .await
            .unwrap();
        return;
    }
    use crate::fleet::history_query::backend_fixture;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let source_config_path = root.join("independent-history-drift-source.json");
    let target_config_path = root.join("independent-history-drift-target.json");
    let source_output = root.join("independent-history-drift-source.result.json");
    let target_output = root.join("independent-history-drift-target.result.json");
    let source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: "http://127.0.0.1:1".into(),
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id: Uuid::new_v4(),
        output: source_output.clone(),
        role: "source".into(),
        expect_failure: true,
        startup_delay_ms: 0,
    };
    let target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        token: token("b"),
        output: target_output.clone(),
        role: "target".into(),
        ..source_config.clone()
    };
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_config_path,
        serde_json::to_vec_pretty(&target_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name = "relay::setup_control::tests::independent_history_endpoint_drift_blocks_preapproved_backend_start";
    let mut target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &target_config_path)
        .env("FERROC_HISTORY_DRIFT_ENDPOINT", "1")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &source_config_path)
        .env("FERROC_HISTORY_DRIFT_ENDPOINT", "1")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let target_pid = target.id().unwrap();
    let source_pid = source.id().unwrap();
    let (target_status, source_status) = tokio::join!(target.wait(), source.wait());
    assert!(target_status.unwrap().success(), "drifted target failed");
    assert!(source_status.unwrap().success(), "drifted source failed");
    let source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&source_output).unwrap()).unwrap();
    let target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&target_output).unwrap()).unwrap();
    assert_eq!(source_result["role"], "source");
    assert_eq!(target_result["role"], "target");
    assert_eq!(source_result["outcome"]["kind"], "error");
    assert_eq!(target_result["outcome"]["kind"], "error");
    assert!(
        source_result["outcome"]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    assert!(
        target_result["outcome"]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    assert_eq!(source_result["sessionError"], serde_json::Value::Null);
    assert_eq!(target_result["sessionError"], serde_json::Value::Null);
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    println!(
        "INDEPENDENT_HISTORY_DRIFT target_pid={} source_pid={} source_result={} target_result={}",
        target_pid, source_pid, source_result, target_result
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_history_certificate_error_does_not_fallback_or_mutate_state() {
    if let Ok(config) = std::env::var("FERROC_HISTORY_CHILD_CONFIG") {
        run_independent_history_process(std::path::Path::new(&config))
            .await
            .unwrap();
        return;
    }
    async fn start_tls_listener() -> (String, tokio::task::JoinHandle<()>) {
        let acceptor = history_tls_acceptor();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            if let Ok((socket, _)) = listener.accept().await {
                let _ = acceptor.accept(socket).await;
            }
        });
        (format!("https://127.0.0.1:{}", address.port()), task)
    }

    use crate::fleet::history_query::backend_fixture;
    use std::{fs, process::Stdio};
    use tokio::process::Command;

    let fixture = backend_fixture(b"abc");
    let root = fixture._temp.path().to_path_buf();
    let source_db_before = fs::read(&fixture.source_db).unwrap();
    let target_db_before = fs::read(&fixture.target_db).unwrap();
    let target_before = fs::read(&fixture.job.destination_path).unwrap();
    let (source_url, source_listener) = start_tls_listener().await;
    let (target_url, target_listener) = start_tls_listener().await;
    let source_config_path = root.join("independent-history-cert-source.json");
    let target_config_path = root.join("independent-history-cert-target.json");
    let source_output = root.join("independent-history-cert-source.result.json");
    let target_output = root.join("independent-history-cert-target.result.json");
    let source_config = IndependentHistoryProcessConfig {
        root: root.clone(),
        identity_root: root.join("identity-a"),
        fleet: fixture.job.fleet_id,
        device: "a".into(),
        peer_device: "b".into(),
        peer_fingerprint: fixture.bf.hex(),
        relay_url: source_url,
        token: token("a"),
        job: fixture.job.clone(),
        source_db: fixture.source_db.clone(),
        target_db: fixture.target_db.clone(),
        task: fixture.task,
        request_id: Uuid::new_v4(),
        output: source_output.clone(),
        role: "source".into(),
        expect_failure: true,
        startup_delay_ms: 0,
    };
    let target_config = IndependentHistoryProcessConfig {
        identity_root: root.join("identity-b"),
        device: "b".into(),
        peer_device: "a".into(),
        peer_fingerprint: fixture.af.hex(),
        relay_url: target_url,
        token: token("b"),
        output: target_output.clone(),
        role: "target".into(),
        ..source_config.clone()
    };
    fs::write(
        &source_config_path,
        serde_json::to_vec_pretty(&source_config).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_config_path,
        serde_json::to_vec_pretty(&target_config).unwrap(),
    )
    .unwrap();
    let executable = std::env::current_exe().unwrap();
    let test_name = "relay::setup_control::tests::independent_history_certificate_error_does_not_fallback_or_mutate_state";
    let mut target = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &target_config_path)
        .env("NO_PROXY", "127.0.0.1,localhost")
        .env("no_proxy", "127.0.0.1,localhost")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut source = Command::new(&executable)
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("FERROC_HISTORY_CHILD_CONFIG", &source_config_path)
        .env("NO_PROXY", "127.0.0.1,localhost")
        .env("no_proxy", "127.0.0.1,localhost")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let target_pid = target.id().unwrap();
    let source_pid = source.id().unwrap();
    let (target_status, source_status) = tokio::join!(target.wait(), source.wait());
    assert!(
        target_status.unwrap().success(),
        "certificate target failed"
    );
    assert!(
        source_status.unwrap().success(),
        "certificate source failed"
    );
    let source_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&source_output).unwrap()).unwrap();
    let target_result: serde_json::Value =
        serde_json::from_slice(&fs::read(&target_output).unwrap()).unwrap();
    assert_eq!(source_result["role"], "source");
    assert_eq!(target_result["role"], "target");
    assert_eq!(source_result["outcome"]["kind"], "error");
    assert_eq!(target_result["outcome"]["kind"], "error");
    assert!(
        source_result["sessionError"]
            .as_str()
            .is_some_and(|error| error.contains("TLS") || error.contains("certificate"))
    );
    assert!(
        target_result["sessionError"]
            .as_str()
            .is_some_and(|error| error.contains("TLS") || error.contains("certificate"))
    );
    assert_eq!(fs::read(&fixture.source_db).unwrap(), source_db_before);
    assert_eq!(fs::read(&fixture.target_db).unwrap(), target_db_before);
    assert_eq!(
        fs::read(&fixture.job.destination_path).unwrap(),
        target_before
    );
    tokio::time::timeout(std::time::Duration::from_secs(2), source_listener)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), target_listener)
        .await
        .unwrap()
        .unwrap();
    println!(
        "INDEPENDENT_HISTORY_CERT_ERROR target_pid={} source_pid={} source_result={} target_result={} tls_leaf=fixture-default-ca-untrusted no_fallback=true",
        target_pid, source_pid, source_result, target_result
    );
}

#[test]
fn native_envelope_rejects_unknown_duplicate_fields_and_bad_phase() {
    let id = Uuid::new_v4();
    let valid = json!({"type":"fleetSetup","request":{"stage":"response","id":id,"payload":"{}"}});
    let mut v = valid.clone();
    v["fromDevice"] = json!("spoofed");
    assert!(serde_json::from_value::<Envelope>(v).is_err());
    let mut v = valid.clone();
    v["request"]["peerDevice"] = json!(B);
    assert!(serde_json::from_value::<Envelope>(v).is_err());
    let mut v = valid;
    v["request"]["stage"] = json!("restart");
    assert!(serde_json::from_value::<Envelope>(v).is_err());
    assert!(serde_json::from_str::<Envelope>(r#"{"type":"fleetSetup","type":"fleetSetup","request":{"stage":"response","id":"00000000-0000-0000-0000-000000000001","payload":"{}"}}"#).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_mcp_explicit_http_start_returns_real_target_report_without_data_ack_upgrade() {
    history_mcp_http_case(false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_mcp_gui_service_explicit_http_query_uses_normal_configuration() {
    history_mcp_http_case(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_mcp_http_retry_after_actual_eof_persists_only_successor_report() {
    history_mcp_http_retry_case(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn history_mcp_http_cancel_held_result_drains_without_successor() {
    history_mcp_http_retry_case(true).await;
}

async fn history_mcp_http_retry_case(cancel: bool) {
    use crate::{
        config::Policy,
        fleet::{
            history_query::{HistoryQueryPeer, backend_fixture},
            identity::EndpointSlot,
            job::LeaseProfile,
            setup_agent::ConfiguredSetupPeer,
            setup_config::SetupProvision,
            source_task_journal::{SourceRemoteHistoryReport, SourceTaskJournal},
        },
        http_mcp::HttpMcp,
        runtime::Runtime,
        transport::{self, HistoryRetryApproval},
    };
    use std::{
        fs,
        sync::{Arc, Mutex, atomic::Ordering},
    };
    let f = backend_fixture(b"abc");
    let root = f._temp.path();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root.join("mcp-retry-relay.db"),
        &url,
        "PUBLIC TEST HISTORY ADMIN",
    )
    .unwrap();
    enroll(&relay, "a");
    enroll(&relay, "b");
    let router = relay.clone().router_with_history();
    let serving = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    f.ia.set_peer_endpoint("b", EndpointSlot::Primary, &url, &f.bf)
        .unwrap();
    f.ib.set_peer_endpoint("a", EndpointSlot::Primary, &url, &f.af)
        .unwrap();
    let mut policy = Policy::new(vec![root.to_path_buf()], false).unwrap();
    policy.allow_transfers = false;
    let source = Arc::new(Runtime::new(policy.clone()));
    let ids = [Uuid::new_v4(), Uuid::new_v4()];
    let config = SetupProvision::history_mcp_fixture(
        f.ia.clone(),
        ConfiguredSetupPeer {
            device: "b".into(),
            fingerprint: f.bf.clone(),
            slot: EndpointSlot::Primary,
            profile: LeaseProfile::SingleOwner,
        },
        f.job.clone(),
        f.source_db.clone(),
        ids.to_vec(),
        45000,
    )
    .unwrap();
    let credentials = |id: &str| transport::Credentials {
        relay_url: url.clone(),
        device_id: id.into(),
        device_token: token(id),
        name: "PUBLIC TEST MCP RETRY".into(),
        paired_at: "test".into(),
    };
    source
        .open_fleet_history_mcp(config, Arc::new(credentials("a")))
        .unwrap();
    let target_scopes = Arc::new(Mutex::new(Vec::new()));
    let captured = target_scopes.clone();
    let identity = f.ib.clone();
    let fingerprint = f.af.clone();
    let job = f.job.clone();
    let database = f.target_db.clone();
    let target_creds = credentials("b");
    let (target_stop, stopped) = tokio::sync::watch::channel(false);
    let target = tokio::spawn(async move {
        transport::run_history_v2_with_retry_until(
            &policy,
            &target_creds,
            &ids,
            Duration::from_secs(45),
            move |runtime, request| {
                let identity = identity.clone();
                let fingerprint = fingerprint.clone();
                let job = job.clone();
                let database = database.clone();
                let captured = captured.clone();
                async move {
                    let scope = runtime.open_fleet_history_queries(
                        identity,
                        HistoryQueryPeer {
                            device: "a".into(),
                            fingerprint,
                            slot: EndpointSlot::Primary,
                        },
                    )?;
                    captured.lock().unwrap().push((request, scope.scope()));
                    let approval = scope.approve_target_history(job, &database)?;
                    Ok(HistoryRetryApproval::Target { scope, approval })
                }
            },
            stopped,
        )
        .await
    });
    await_requery_history_target(&relay).await;
    let target_generation = relay.devices.lock().unwrap()["b"].generation.clone();
    let source_before = fs::read(&f.source_db).unwrap();
    let old_rows_before = source_legacy_rows(&f.source_db);
    let target_before = fs::read(&f.target_db).unwrap();
    let bytes_before = fs::read(&f.job.destination_path).unwrap();
    relay
        .hold_dropped_history_result
        .store(true, Ordering::SeqCst);
    relay
        .drop_next_history_result_socket
        .store(true, Ordering::SeqCst);
    let ready = relay.history_result_ready_for_test();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let bearer = crate::http_mcp::random_token();
    let http = HttpMcp::new(source.clone(), address, bearer.clone()).unwrap();
    let router = http.router();
    let (http_stop, http_stopped) = tokio::sync::oneshot::channel();
    let http_server = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = http_stopped.await;
            })
            .await
            .unwrap()
    });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let endpoint = format!("http://{address}/mcp");
    let post = |v: Value| {
        client
            .post(&endpoint)
            .bearer_auth(&bearer)
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-06-18")
            .json(&v)
    };
    let init=post(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).send().await.unwrap();
    let session = init.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .header("mcp-session-id", &session)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::ACCEPTED
    );
    let call = |op: &str| {
        post(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"transfer_reconcile","arguments":{"operation":op,"requestId":ids[0]}}})).header("mcp-session-id",&session)
    };
    let decode = |reply: Value| {
        assert_ne!(reply["result"]["isError"], true, "{reply}");
        serde_json::from_str::<Value>(reply["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap()
    };
    let before = decode(call("get").send().await.unwrap().json().await.unwrap());
    assert_eq!(before["phase"], "ready");
    assert!(!relay.devices.lock().unwrap().contains_key("a"));
    assert_eq!(fs::read(&f.source_db).unwrap(), source_before);
    decode(call("start").send().await.unwrap().json().await.unwrap());
    timeout(Duration::from_secs(10), ready.notified())
        .await
        .unwrap();
    let old_source_generation = relay.devices.lock().unwrap()["a"].generation.clone();
    let pending = decode(call("get").send().await.unwrap().json().await.unwrap());
    assert_eq!(pending["phase"], "running");
    assert_eq!(pending["reportsReadDeferred"], true);
    assert_eq!(pending["reports"], json!([]));
    if cancel {
        decode(call("cancel").send().await.unwrap().json().await.unwrap());
    } else {
        // The target must independently re-approve and authenticate before the
        // blocked source socket is released with EOF. No timer orders peers.
        relay.drop_connection_for_test("b");
        timeout(Duration::from_secs(10), async {
            loop {
                if relay.devices.lock().unwrap().get("b").is_some_and(|v| {
                    v.history_version == Some(2) && v.generation != target_generation
                }) {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }
    relay.history_result_release.notify_one();
    let terminal = timeout(Duration::from_secs(15), async {
        loop {
            let body = decode(call("get").send().await.unwrap().json().await.unwrap());
            if !body["queryActive"].as_bool().unwrap() {
                break body;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        terminal["phase"],
        if cancel {
            "cancelledLocally"
        } else {
            "completedLocalQuery"
        }
    );
    assert_eq!(terminal["remoteAckDelivery"], "unknown");
    if cancel {
        target_stop.send(true).unwrap();
    }
    let result = timeout(Duration::from_secs(10), target)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.is_ok(), !cancel, "target {result:?}");
    let scopes = target_scopes.lock().unwrap().clone();
    assert_eq!(scopes.len(), if cancel { 1 } else { 2 });
    let journal = SourceTaskJournal::open(&f.source_db)
        .expect("source native fence released before terminal");
    assert!(journal.get_remote_history_report(ids[0]).unwrap().is_none());
    let next = journal.get_remote_history_report(ids[1]).unwrap();
    let reports: Vec<SourceRemoteHistoryReport> =
        serde_json::from_value(terminal["reports"].clone()).unwrap();
    if cancel {
        assert!(next.is_none());
        assert!(reports.is_empty());
    } else {
        assert_ne!(scopes[0].1, scopes[1].1);
        assert_eq!(scopes[0].0, ids[0]);
        assert_eq!(scopes[1].0, ids[1]);
        let report = next.unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            serde_json::to_value(&reports[0]).unwrap()
        );
        assert_eq!(report.request_id, ids[1]);
        assert_eq!(report.target_scope, scopes[1].1);
        assert_ne!(report.source_scope, report.target_scope);
        assert_ne!(report.request_id, report.wire_request_id);
        assert_eq!(report.target_history.receipt(), Some(&f.receipt));
        assert_eq!(report.job_digest, f.job.digest().unwrap());
        assert_eq!(
            report.target_history.remote_ack_delivery(),
            crate::fleet::journal::RemoteAckDelivery::Unknown
        );
    }
    drop(journal);
    let current_rows = source_legacy_rows(&f.source_db);
    assert_eq!(&current_rows[..2], &old_rows_before[..2]);
    if cancel {
        assert_eq!(current_rows[2], old_rows_before[2]);
    }
    assert_source_used_ids(&f.source_db, if cancel { &ids[..1] } else { &ids });
    let duplicate = decode(call("start").send().await.unwrap().json().await.unwrap());
    assert_eq!(duplicate["phase"], terminal["phase"]);
    assert!(!relay.devices.lock().unwrap().contains_key("a"));
    assert_eq!(fs::read(&f.target_db).unwrap(), target_before);
    assert_eq!(fs::read(&f.job.destination_path).unwrap(), bytes_before);
    println!(
        "MCP_HISTORY_RETRY actual_http=true cancelled={} old_request_report=false successor_reports={} target_approval_scopes={} old_source_generation={} source_fence_reopened=true target_bytes_unchanged=true original_data_ack=unknown",
        cancel,
        reports.len(),
        scopes.len(),
        old_source_generation
    );
    http.close();
    let _ = http_stop.send(());
    http_server.await.unwrap();
    http.wait_idle().await;
    source.shutdown().await;
    serving.abort();
    let _ = serving.await;
}

async fn history_mcp_http_case(gui_host: bool) {
    use crate::{
        config::Policy,
        fleet::{
            history_query::{HistoryQueryPeer, backend_fixture},
            identity::EndpointSlot,
            job::LeaseProfile,
            setup_agent::ConfiguredSetupPeer,
            setup_config::SetupProvision,
            source_task_journal::SourceRemoteHistoryReport,
        },
        http_mcp::HttpMcp,
        runtime::Runtime,
        transport::{self, HistorySession},
    };
    use std::sync::Arc;
    let f = backend_fixture(b"abc");
    let root = f._temp.path();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let relay = Relay::new(
        &root.join("mcp-query-relay.db"),
        &url,
        "PUBLIC TEST HISTORY ADMIN",
    )
    .unwrap();
    enroll(&relay, "a");
    enroll(&relay, "b");
    let router = relay.clone().router_with_history();
    let relay_server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    f.ia.set_peer_endpoint("b", EndpointSlot::Primary, &url, &f.bf)
        .unwrap();
    f.ib.set_peer_endpoint("a", EndpointSlot::Primary, &url, &f.af)
        .unwrap();
    let mut policy = Policy::new(vec![root.to_path_buf()], false).unwrap();
    policy.allow_transfers = false;
    let source = Arc::new(Runtime::new(policy.clone()));
    let target = Arc::new(Runtime::new(policy));
    let first = Uuid::new_v4();
    let ids = vec![first, Uuid::new_v4()];
    let configured_ids = ids.clone();
    let cfg = SetupProvision::history_mcp_fixture(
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
    let credentials = |device: &str| transport::Credentials {
        relay_url: url.clone(),
        device_id: device.into(),
        device_token: token(device),
        name: "PUBLIC TEST HISTORY MCP".into(),
        paired_at: "2026-11-25T00:00:00Z".into(),
    };
    if !gui_host {
        source
            .open_fleet_history_mcp(cfg, Arc::new(credentials("a")))
            .unwrap();
    }
    let scope = target
        .open_fleet_history_queries(
            f.ib.clone(),
            HistoryQueryPeer {
                device: "a".into(),
                fingerprint: f.af.clone(),
                slot: EndpointSlot::Primary,
            },
        )
        .unwrap();
    let approval = scope
        .approve_target_history(f.job.clone(), &f.target_db)
        .unwrap();
    let (backend, outbox) = target.open_fleet_history_backend(scope).unwrap();
    let done = backend
        .arm_target_with_consumption(first, approval)
        .unwrap();
    let target_backend = backend.clone();
    let session = HistorySession::new_with_consumption(backend, outbox)
        .unwrap()
        .with_completion(done);
    let tr = target.clone();
    let creds = credentials("b");
    let (target_stop, target_stopped) = tokio::sync::watch::channel(false);
    let peer = tokio::spawn(async move {
        transport::run_with_history_observed_until(tr, &creds, session, &|_| {}, target_stopped)
            .await
    });
    await_requery_history_target(&relay).await;
    let target_before = std::fs::read(&f.target_db).unwrap();
    let bytes_before = std::fs::read(&f.job.destination_path).unwrap();
    let source_before = std::fs::read(&f.source_db).unwrap();
    let mut gui_child = None;
    let mut local_http = None;
    let mut local_stop = None;
    let mut local_server = None;
    let gui_stop = root.join("gui-stop-request");
    let (endpoint, bearer) = if gui_host {
        let home = root.join("gui-home");
        std::fs::create_dir(&home).unwrap();
        transport::save_credentials(&home.join("device.json"), &credentials("a"))
            .await
            .unwrap();
        let round = Uuid::new_v4();
        let setup = root.join("gui-history.json");
        let value = json!({"version":2,"identityStore":root.join("identity-a"),"fleet":f.job.fleet_id,"device":"a","protection":{"kind":"suppliedKeyEnv","name":"FERROC_HISTORY_GUI_WRAP"},"peer":{"device":"b","fingerprint":f.bf.hex(),"slot":"primary","profile":"singleOwner"},"rounds":[{"id":round,"role":"source","job":f.job,"sourceSession":Uuid::new_v4(),"targetSession":Uuid::new_v4(),"chunkBytes":65536,"leaseMs":300000,"issuedAtMs":f.job.deadline_ms.saturating_sub(7300000),"authorizationId":Uuid::new_v4(),"keyEpoch":Uuid::new_v4()}],"history":{"mcp":true,"roundId":round,"requestId":first,"sourceTaskDb":f.source_db,"consumptionProof":true,"retry":{"requestIds":configured_ids,"budgetMs":45000}}});
        std::fs::write(&setup, serde_json::to_vec(&value).unwrap()).unwrap();
        let client_path = root.join("gui-client-private.json");
        let config = root.join("gui-child.json");
        std::fs::write(&config,serde_json::to_vec(&json!({"root":root,"home":home,"relay":url,"setup":setup,"client":client_path,"stop":gui_stop})).unwrap()).unwrap();
        gui_child = Some(
            tokio::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "relay::setup_control::tests::history_mcp_gui_service_child",
                    "--nocapture",
                ])
                .env("FERROC_HISTORY_GUI_CONFIG", &config)
                .env("FERROC_HISTORY_GUI_WRAP", "41".repeat(32))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap(),
        );
        timeout(Duration::from_secs(20), async {
            while !client_path.exists() {
                if let Some(status) = gui_child.as_mut().unwrap().try_wait().unwrap() {
                    panic!("GUI fixture exited before ready: {status}");
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let c: Value = serde_json::from_slice(&std::fs::read(&client_path).unwrap()).unwrap();
        (
            c["mcpServers"]["ferroc"]["url"]
                .as_str()
                .unwrap()
                .to_owned(),
            c["mcpServers"]["ferroc"]["headers"]["Authorization"]
                .as_str()
                .unwrap()
                .strip_prefix("Bearer ")
                .unwrap()
                .to_owned(),
        )
    } else {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let bearer = crate::http_mcp::random_token();
        let http = HttpMcp::new(source.clone(), address, bearer.clone()).unwrap();
        let router = http.router();
        let (stop, rx) = tokio::sync::oneshot::channel();
        let serving = tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await
                .unwrap()
        });
        local_http = Some(http);
        local_stop = Some(stop);
        local_server = Some(serving);
        (format!("http://{address}/mcp"), bearer)
    };
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |v: Value| {
        client
            .post(&endpoint)
            .bearer_auth(&bearer)
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", "2025-06-18")
            .json(&v)
    };
    let init=post(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).send().await.unwrap();
    let session = init.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .header("mcp-session-id", &session)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::ACCEPTED
    );
    let call = |op: &str| {
        post(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"transfer_reconcile","arguments":{"operation":op,"requestId":first}}})).header("mcp-session-id",&session)
    };
    let ready: Value = call("get").send().await.unwrap().json().await.unwrap();
    assert_ne!(ready["result"]["isError"], true);
    let body: Value =
        serde_json::from_str(ready["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["phase"], "ready");
    assert!(!relay.devices.lock().unwrap().contains_key("a"));
    assert_eq!(std::fs::read(&f.source_db).unwrap(), source_before);
    let started: Value = call("start").send().await.unwrap().json().await.unwrap();
    assert_ne!(started["result"]["isError"], true);
    let body = timeout(Duration::from_secs(8), async {
        loop {
            let reply: Value = call("get").send().await.unwrap().json().await.unwrap();
            assert_ne!(reply["result"]["isError"], true, "{reply}");
            let body: Value =
                serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap())
                    .unwrap();
            if body["phase"] == "completedLocalQuery" && !body["queryActive"].as_bool().unwrap() {
                break body;
            }
            assert_ne!(body["phase"], "failed", "{body}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let reports: Vec<SourceRemoteHistoryReport> =
        serde_json::from_value(body["reports"].clone()).unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].request_id, first);
    assert_eq!(reports[0].target_history.receipt(), Some(&f.receipt));
    assert_eq!(
        reports[0].target_history.remote_ack_delivery(),
        crate::fleet::journal::RemoteAckDelivery::Unknown
    );
    assert_eq!(body["remoteAckDelivery"], "unknown");
    assert_eq!(std::fs::read(&f.target_db).unwrap(), target_before);
    assert_eq!(
        std::fs::read(&f.job.destination_path).unwrap(),
        bytes_before
    );
    timeout(Duration::from_secs(5), async {
        loop {
            if target_backend.snapshot(first).unwrap().phase
                == crate::fleet::history_query_backend::HistoryBackendPhase::Finished
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    target_stop.send(true).unwrap();
    timeout(Duration::from_secs(5), peer)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let duplicate: Value = call("start").send().await.unwrap().json().await.unwrap();
    assert_ne!(duplicate["result"]["isError"], true);
    assert!(!relay.devices.lock().unwrap().contains_key("a"));
    if let Some(http) = local_http {
        http.close();
        let _ = local_stop.take().unwrap().send(());
        local_server.take().unwrap().await.unwrap();
        http.wait_idle().await;
    }
    if let Some(child) = gui_child {
        std::fs::write(&gui_stop, b"stop").unwrap();
        let output = timeout(Duration::from_secs(10), child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert!(
            output.status.success(),
            "GUI child: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    source.shutdown().await;
    target.shutdown().await;
    relay_server.abort();
    let _ = relay_server.await;
}

// Spawned only by the GUI-service fixture, with child-local environment.
#[test]
#[ignore]
fn history_mcp_gui_service_child() {
    use crate::gui_service::{GuiOptions, GuiService};
    let Ok(path) = std::env::var("FERROC_HISTORY_GUI_CONFIG") else {
        return;
    };
    let v: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let p = |key: &str| std::path::PathBuf::from(v[key].as_str().unwrap());
    let service = GuiService::new().unwrap();
    let control = service.control();
    control
        .start(GuiOptions {
            root: p("root"),
            bind: "127.0.0.1:0".parse().unwrap(),
            allow_shell: false,
            allow_transfers: true,
            proxy: None,
            no_proxy: true,
            ca_cert: None,
            relay: Some(v["relay"].as_str().unwrap().into()),
            home: p("home"),
            name: "PUBLIC TEST HISTORY GUI".into(),
            fleet_setup: Some(p("setup")),
        })
        .unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(15);
    while control.snapshot().relay != "本机显式历史查询待命" {
        assert!(
            std::time::Instant::now() < end,
            "GUI history facade did not reach local ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // Secret-bearing local client config stays in the private fixture, not logs.
    std::fs::write(p("client"), control.client_config().unwrap()).unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(60);
    while !p("stop").exists() {
        assert!(
            std::time::Instant::now() < end,
            "GUI fixture caller did not stop"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    control.stop().unwrap();
    service.finish().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_cli_history_mcp_mode_is_refused_before_network() {
    real_cli_history_query(HistoryCliCase::McpMode).await;
}
