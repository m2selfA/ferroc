use super::*;
use crate::fleet::{
    candidate::DirectClaim,
    candidate_exchange::{CANDIDATE_PAYLOAD_BYTES, CandidateExchange},
    job::{JobSpec, RoutePolicy},
    route_strategy::{RoutePlan, RoutePreference},
    setup_lease::SetupLease,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

async fn join_candidate(url: &str, id: &str, version: u64, setup: bool) -> Client {
    let endpoint = crate::transport::websocket_url(url).unwrap();
    let mut ws = Network::direct()
        .websocket(endpoint, &token(id), WebSocketConfig::default())
        .await
        .unwrap()
        .unwrap();
    let mut hello = json!({"type":"hello","protocol":1,"device":{"deviceId":id},"tools":[],"fleetCandidateProtocol":version});
    if setup {
        hello["fleetSetupProtocol"] = json!(1);
    }
    ws.send(Message::text(hello.to_string())).await.unwrap();
    ws
}

pub(super) async fn candidate_socket(url: &str, id: &str) -> Client {
    let mut ws = join_candidate(url, id, 1, true).await;
    let welcome = receive(&mut ws).await.unwrap();
    assert_eq!(welcome["type"], "welcome");
    assert_eq!(welcome["fleetSetupProtocol"], 1);
    assert_eq!(welcome["fleetCandidateProtocol"], 1);
    assert!(welcome.get("fleetDataProtocol").is_none());
    ws
}

pub(super) async fn exchange_live(
    id: Uuid,
    a: SetupLease,
    b: SetupLease,
    ws_a: &mut Client,
    ws_b: &mut Client,
) -> (SetupLease, SetupLease) {
    let server = "192.0.2.20:3478".parse().unwrap();
    let a_addr = "192.0.2.21:45001".parse().unwrap();
    let b_addr = "192.0.2.22:45002".parse().unwrap();
    let plan = RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(10),
    )
    .unwrap();
    let mut a = CandidateExchange::start(
        a,
        &plan,
        id,
        DirectClaim::new(server, b_addr, 100, 50_000).unwrap(),
        (server, a_addr),
    )
    .unwrap();
    let mut b = CandidateExchange::start(
        b,
        &plan,
        id,
        DirectClaim::new(server, a_addr, 100, 50_000).unwrap(),
        (server, b_addr),
    )
    .unwrap();
    timeout_at_probe(&plan, async {
        for (ws, exchange) in [(&mut *ws_a, &mut a), (&mut *ws_b, &mut b)] {
            let text = String::from_utf8(exchange.take_outbound().unwrap().to_vec()).unwrap();
            send(ws, json!({"stage":"candidate","id":id,"payload":text})).await;
            exchange.report_written().unwrap();
        }
        for (ws, exchange, from_device) in [(ws_a, &mut a, B), (ws_b, &mut b, A)] {
            let message = receive(ws).await.unwrap();
            assert_eq!(message["type"], "fleetSetup");
            assert_eq!(message["stage"], "candidate");
            assert_eq!(message["id"], id.to_string());
            assert_eq!(message["fromDevice"], from_device);
            exchange
                .receive(message["payload"].as_str().unwrap().as_bytes())
                .unwrap();
        }
        (a.finish().unwrap(), b.finish().unwrap())
    })
    .await
}

async fn timeout_at_probe<T>(plan: &RoutePlan, task: impl Future<Output = T>) -> T {
    tokio::time::timeout_at(plan.direct_until().unwrap(), task)
        .await
        .unwrap()
}

// The relay does not validate signatures. These raw fixtures test forwarding
// policy only; the live exchange above uses independently authenticated owners.
fn public_candidate(id: Uuid) -> String {
    let mut raw = [0; 109];
    raw[0] = 1;
    raw[1..17].copy_from_slice(id.as_bytes());
    raw[17..23].copy_from_slice(&[192, 0, 2, 20, 13, 150]);
    raw[23..29].copy_from_slice(&[192, 0, 2, 21, 175, 201]);
    raw[29..37].copy_from_slice(&100u64.to_be_bytes());
    raw[37..45].copy_from_slice(&900u64.to_be_bytes());
    let text = URL_SAFE_NO_PAD.encode(raw);
    assert_eq!(text.len(), CANDIDATE_PAYLOAD_BYTES);
    text
}

fn direct_offer(profile: u64) -> String {
    let mut offer: Value = serde_json::from_str(&public_offer(A, B, 1)).unwrap();
    let mut job: JobSpec = serde_json::from_value(offer["job"].clone()).unwrap();
    job.route = RoutePolicy::DirectPreferred;
    offer["grant"]["jobDigest"] = json!(job.digest().unwrap());
    offer["job"] = json!(job);
    offer["profile"] = json!(profile);
    offer.to_string()
}

#[tokio::test]
async fn candidate_negotiation_requires_supported_setup_socket() {
    let (_root, url, relay, _broker, server) = start_server(true).await;
    let mut wrong_version = join_candidate(&url, A, 2, true).await;
    assert!(receive(&mut wrong_version).await.is_none());
    let mut without_setup = join_candidate(&url, A, 1, false).await;
    assert!(receive(&mut without_setup).await.is_none());
    let mut ordinary = join(&url, A, None, false).await;
    assert!(
        receive(&mut ordinary)
            .await
            .unwrap()
            .get("fleetCandidateProtocol")
            .is_none()
    );
    drop(ordinary);
    offline(&relay).await;
    server.abort();
    let _ = server.await;

    let (_root, url, _relay, _broker, server) = start_server(false).await;
    let mut unavailable = join_candidate(&url, A, 1, true).await;
    assert_eq!(
        receive(&mut unavailable).await.unwrap()["code"],
        "FLEET_SETUP_UNAVAILABLE"
    );
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn one_sided_opt_in_keeps_legacy_setup_and_denies_candidates() {
    let (_root, url, relay, broker, server) = start_server(true).await;
    let mut a = candidate_socket(&url, A).await;
    let mut b = native(&url, B).await;
    let id = Uuid::new_v4();
    let offer = direct_offer(1);
    let response = public_response(&offer);
    let confirmation = public_confirmation(&response);
    send(
        &mut a,
        json!({"stage":"offer","id":id,"peerDevice":B,"payload":offer}),
    )
    .await;
    assert_eq!(receive(&mut b).await.unwrap()["stage"], "offer");
    send(
        &mut b,
        json!({"stage":"response","id":id,"payload":response}),
    )
    .await;
    assert_eq!(receive(&mut a).await.unwrap()["stage"], "response");
    send(
        &mut a,
        json!({"stage":"confirmation","id":id,"payload":confirmation}),
    )
    .await;
    assert_eq!(receive(&mut b).await.unwrap()["stage"], "confirmation");
    send(
        &mut a,
        json!({"stage":"candidate","id":id,"payload":public_candidate(id)}),
    )
    .await;
    assert!(receive(&mut a).await.is_none());
    assert_eq!(broker.counts(), (0, 1));
    drop(b);
    offline(&relay).await;
    server.abort();
    let _ = server.await;
}

fn prepared_broker(offer: String) -> (SetupBroker, Instant, Uuid, Peer, Peer, Delivery) {
    let broker = SetupBroker::default();
    let now = Instant::now();
    let id = Uuid::new_v4();
    let a = Peer::new(A, "source-gen").unwrap();
    let b = Peer::new(B, "target-gen").unwrap();
    let response = public_response(&offer);
    let confirmation = public_confirmation(&response);
    broker
        .offer_for_candidates(id, a.clone(), b.clone(), offer, now)
        .unwrap();
    broker.response(id, &b, response, now).unwrap();
    let queued = broker.confirmation(id, &a, confirmation, now).unwrap();
    (broker, now, id, a, b, queued)
}

#[test]
fn delivery_requires_the_confirmation_and_retires_only_after_both_writes() {
    let (broker, now, id, a, b, confirmation) = prepared_broker(direct_offer(1));
    let old = Peer::new(A, "old-gen").unwrap();
    let payload = public_candidate(id);
    assert!(broker.candidate(id, &old, payload.clone(), now).is_err());
    let left = broker.candidate(id, &a, payload.clone(), now).unwrap();
    assert_eq!(left.recipient(), &b);
    assert!(broker.delivery_allowed(&left, now).is_err());
    broker.sent(&confirmation);
    broker.delivery_allowed(&left, now).unwrap();
    broker.sent(&left);
    assert_eq!(broker.counts(), (1, 1));
    let right = broker.candidate(id, &b, payload, now).unwrap();
    assert_eq!(right.recipient(), &a);
    broker.delivery_allowed(&right, now).unwrap();
    broker.sent(&right);
    assert_eq!(broker.counts(), (0, 1));
    assert!(broker.candidate(id, &a, public_candidate(id), now).is_err());
}

#[test]
fn candidate_failures_keep_spent_setup_and_cut_queued_delivery() {
    for failure in ["duplicate", "foreign round", "disconnect", "deadline"] {
        let (broker, now, id, a, b, confirmation) = prepared_broker(direct_offer(1));
        broker.sent(&confirmation);
        let queued = broker.candidate(id, &a, public_candidate(id), now).unwrap();
        match failure {
            "duplicate" => assert!(broker.candidate(id, &a, public_candidate(id), now).is_err()),
            "foreign round" => assert!(
                broker
                    .candidate(id, &b, public_candidate(Uuid::new_v4()), now)
                    .is_err()
            ),
            "disconnect" => broker.disconnected(&b),
            "deadline" => broker.expire(now + Duration::from_secs(30)),
            _ => unreachable!(),
        }
        assert!(broker.delivery_allowed(&queued, now).is_err(), "{failure}");
        assert_eq!(broker.counts(), (0, 1));
    }
}

#[tokio::test]
async fn queued_candidate_rechecks_devices_and_generations_before_write() {
    let (_root, url, relay, broker, server) = start_server(true).await;
    let ws_a = candidate_socket(&url, A).await;
    let ws_b = candidate_socket(&url, B).await;
    let peer = |device| {
        let devices = relay.devices.lock().unwrap();
        Peer::new(device, &devices[device].generation).unwrap()
    };
    let a = peer(A);
    let b = peer(B);
    let id = Uuid::new_v4();
    let now = Instant::now();
    let offer = direct_offer(1);
    let response = public_response(&offer);
    let confirmation = public_confirmation(&response);
    broker
        .offer_for_candidates(id, a.clone(), b.clone(), offer, now)
        .unwrap();
    broker.response(id, &b, response, now).unwrap();
    broker.sent(&broker.confirmation(id, &a, confirmation, now).unwrap());
    let queued = broker.candidate(id, &a, public_candidate(id), now).unwrap();
    let deliver = || may_deliver(&relay, &broker, &queued, B, &b.generation);
    deliver().unwrap();

    let b_hash = super::super::super::hash(&token(B));
    relay
        .store
        .put("device", B, &json!({"tokenHash":b_hash,"paused":true}), 600)
        .unwrap();
    assert!(
        deliver()
            .unwrap_err()
            .to_string()
            .contains("paused/credential rotated")
    );
    enroll(&relay, B);
    deliver().unwrap();

    let a_hash = super::super::super::hash(&token(A));
    relay.store.delete("device_token", &a_hash).unwrap();
    assert!(
        deliver()
            .unwrap_err()
            .to_string()
            .contains("credential revoked")
    );
    enroll(&relay, A);
    deliver().unwrap();

    let replacement = candidate_socket(&url, B).await;
    let new = peer(B);
    assert_ne!(new.generation, b.generation);
    assert!(
        deliver()
            .unwrap_err()
            .to_string()
            .contains("stale/unconfigured")
    );
    assert!(may_deliver(&relay, &broker, &queued, B, &new.generation).is_err());
    broker.failed(&queued);
    assert_eq!(broker.counts(), (0, 1));

    drop((ws_a, ws_b, replacement));
    offline(&relay).await;
    server.abort();
    let _ = server.await;
}

#[test]
fn relay_only_and_rotating_grants_do_not_keep_candidate_slots() {
    for offer in [public_offer(A, B, 1), direct_offer(0)] {
        let (broker, now, id, a, _, confirmation) = prepared_broker(offer);
        broker.sent(&confirmation);
        assert_eq!(broker.counts(), (0, 1));
        assert!(broker.candidate(id, &a, public_candidate(id), now).is_err());
    }
}
