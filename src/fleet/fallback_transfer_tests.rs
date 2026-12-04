use super::*;
use crate::{
    fleet::{
        identity::new_private,
        inventory::InventoryLimits,
        journal::JobKey,
        route_control::ApprovedDataRoutes,
        setup::{SetupConfirmation, SetupOffer, SetupPeer, SetupResponse},
        transport_driver::{TransferOutcome, TransferPlanSnapshot, drive_leased_transfer},
    },
    relay::{Relay, hash},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

fn token(device: &str) -> String {
    format!("PUBLIC_FALLBACK_TRANSFER_{device}")
}

type Control = WebSocketStream<reqwest::Upgraded>;

async fn put(ws: &mut Control, frame: Value) {
    ws.send(Message::text(frame.to_string())).await.unwrap();
}

async fn get(ws: &mut Control) -> Value {
    loop {
        match ws.next().await.unwrap().unwrap() {
            Message::Text(s) => {
                let v: Value = serde_json::from_str(&s).unwrap();
                if v["type"] == "ping" {
                    put(ws, json!({"type":"pong","ts":v["ts"]})).await;
                } else {
                    return v;
                }
            }
            Message::Ping(p) => ws.send(Message::Pong(p)).await.unwrap(),
            Message::Pong(_) => (),
            _ => panic!("control connection closed"),
        }
    }
}

async fn join(url: &str, id: &str) -> Control {
    let mut ws = Network::direct()
        .websocket(
            crate::transport::websocket_url(url).unwrap(),
            &token(id),
            WebSocketConfig::default(),
        )
        .await
        .unwrap()
        .unwrap();
    put(&mut ws,json!({"type":"hello","protocol":1,"device":{"deviceId":id},"tools":[],"fleetSetupProtocol":1,"fleetCandidateProtocol":1,"fleetDataProtocol":1})).await;
    let welcome = get(&mut ws).await;
    for key in [
        "fleetSetupProtocol",
        "fleetCandidateProtocol",
        "fleetDataProtocol",
    ] {
        assert_eq!(welcome[key], 1);
    }
    ws
}

async fn phase(
    from: &mut Control,
    to: &mut Control,
    id: Uuid,
    stage: &str,
    sender: &str,
    mut request: Value,
) -> String {
    request["stage"] = json!(stage);
    request["id"] = json!(id);
    put(from, json!({"type":"fleetSetup","request":request})).await;
    let v = get(to).await;
    assert_eq!(v["stage"], stage);
    assert_eq!(v["id"], id.to_string());
    assert_eq!(v["fromDevice"], sender);
    v["payload"].as_str().unwrap().to_owned()
}

async fn live_setup(
    t: &Two,
    id: Uuid,
    wa: &mut Control,
    wb: &mut Control,
) -> (
    crate::fleet::setup_lease::SetupLease,
    crate::fleet::setup_lease::SetupLease,
) {
    let pa = SetupPeer {
        device: B,
        expected_fingerprint: &t.fb,
        endpoint_slot: EndpointSlot::Primary,
        profile: LeaseProfile::SingleOwner,
    };
    let pb = SetupPeer {
        device: A,
        expected_fingerprint: &t.fa,
        endpoint_slot: EndpointSlot::Primary,
        profile: LeaseProfile::SingleOwner,
    };
    let (a, offer) = t.ra.begin_fleet_setup(&t.a, &t.proposal, pa, 200).unwrap();
    let text = phase(
        wa,
        wb,
        id,
        "offer",
        A,
        json!({"peerDevice":B,"payload":String::from_utf8(offer.encode().unwrap()).unwrap()}),
    )
    .await;
    let (b, response) =
        t.rb.accept_fleet_setup(
            &t.b,
            &t.proposal,
            pb,
            SetupOffer::decode(text.as_bytes()).unwrap(),
            200,
        )
        .unwrap();
    let text = phase(
        wb,
        wa,
        id,
        "response",
        B,
        json!({"payload":String::from_utf8(response.encode().unwrap()).unwrap()}),
    )
    .await;
    let (a, confirmation) = a
        .confirm(SetupResponse::decode(text.as_bytes()).unwrap(), 200)
        .unwrap();
    let text = phase(
        wa,
        wb,
        id,
        "confirmation",
        A,
        json!({"payload":String::from_utf8(confirmation.encode().unwrap()).unwrap()}),
    )
    .await;
    let b = b
        .finish(SetupConfirmation::decode(text.as_bytes()).unwrap(), 200)
        .unwrap();
    (
        t.ra.authenticate_fleet_setup(
            a,
            local(t, 'a'),
            Direction::SourceToTarget,
            synthetic_anchor(),
        )
        .unwrap(),
        t.rb.authenticate_fleet_setup(
            b,
            local(t, 'b'),
            Direction::TargetToSource,
            synthetic_anchor(),
        )
        .unwrap(),
    )
}

struct RelayFixture {
    url: String,
    approval: crate::fleet::route_control::LocalRouteApprovals,
    server: tokio::task::JoinHandle<()>,
}
impl Drop for RelayFixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn relay(t: &Two) -> RelayFixture {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let relay = Relay::new(
        &t.root.path().join("relay.db"),
        &url,
        "PUBLIC FALLBACK TRANSFER PASSWORD",
    )
    .unwrap();
    for id in [A, B] {
        let h = hash(&token(id));
        relay
            .store
            .put("device", id, &json!({"tokenHash":h,"paused":false}), 600)
            .unwrap();
        relay
            .store
            .put("device_token", &h, &json!({"deviceId":id}), 600)
            .unwrap();
    }
    t.a.set_peer_endpoint(B, EndpointSlot::Primary, &url, &t.fb)
        .unwrap();
    t.b.set_peer_endpoint(A, EndpointSlot::Primary, &url, &t.fa)
        .unwrap();
    let (router, approval) = relay.router_with_local_route_approvals(ApprovedDataRoutes::empty());
    let server = tokio::spawn(async move {
        axum::serve(socket, router).await.unwrap();
    });
    RelayFixture {
        url,
        approval,
        server,
    }
}

async fn prepare_retired(
    t: &Two,
    relay: &RelayFixture,
    tls: &std::path::Path,
    id: Uuid,
    wa: &mut Control,
    wb: &mut Control,
    bad_pin: bool,
) -> (Result<RetirementExchange>, Result<RetirementExchange>) {
    let (la, lb) = live_setup(t, id, wa, wb).await;
    let (a, b) = (route(), route());
    relay
        .approval
        .approve_fallback(
            id,
            A,
            B,
            t.proposal.clone(),
            Duration::from_secs(60),
            a.deadline().min(b.deadline()).into_std(),
        )
        .unwrap();
    let stun = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let sink = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mapped = sink.local_addr().unwrap();
    let oa = observe(&a, &stun, None).await;
    let ob = observe(&b, &stun, (!bad_pin).then_some(mapped)).await;
    let source = oa.local_addr();
    let claim = |(srv, addr)| DirectClaim::new(srv, addr, 100, 50_000).unwrap();
    let mut ca =
        CandidateExchange::start_observed(la, &a, id, claim(ob.observation()), &oa).unwrap();
    let mut cb =
        CandidateExchange::start_observed(lb, &b, id, claim(oa.observation()), &ob).unwrap();
    let sa = String::from_utf8(ca.take_outbound().unwrap().to_vec()).unwrap();
    let sb = String::from_utf8(cb.take_outbound().unwrap().to_vec()).unwrap();
    let received_a = phase(wa, wb, id, "candidate", A, json!({"payload":sa})).await;
    ca.report_written().unwrap();
    cb.receive(received_a.as_bytes()).unwrap();
    let received_b = phase(wb, wa, id, "candidate", B, json!({"payload":sb})).await;
    cb.report_written().unwrap();
    ca.receive(received_b.as_bytes()).unwrap();
    let pa = a
        .approve_direct_addresses(source, ob.observation().1)
        .unwrap();
    let pb = b.approve_direct_addresses(ob.local_addr(), source).unwrap();
    let (a, b, ()) = tokio::join!(
        Box::pin(RetirementExchange::probe(
            ca,
            a,
            pa,
            oa,
            "localhost",
            trust(tls, "client", if bad_pin { "other" } else { "server" })
        )),
        Box::pin(RetirementExchange::probe(
            cb,
            b,
            pb,
            ob,
            "localhost",
            trust(tls, "server", "client")
        )),
        async {
            if !bad_pin {
                let mut packet = [0; 1500];
                let (n, addr) = timeout(Duration::from_secs(2), sink.recv_from(&mut packet))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(addr, source);
                assert!(n >= 1200);
            }
        }
    );
    (a, b)
}

enum Case {
    Complete,
    WrongTicket,
    LostAcceptance,
    BadPin,
    ReplayAfterData,
    ConflictingAcceptance,
    DuplicateRetirement,
}

async fn transfer(case: Case) {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let r = relay(&t).await;
    let id = Uuid::new_v4();
    let (mut wa, mut wb) = tokio::join!(join(&r.url, A), join(&r.url, B));
    let bad_pin = matches!(case, Case::BadPin);
    let (a, b) = Box::pin(prepare_retired(
        &t,
        &r,
        tls.path(),
        id,
        &mut wa,
        &mut wb,
        bad_pin,
    ))
    .await;
    if bad_pin {
        use crate::fleet::route_strategy::DirectFailure;
        let error = a.err().expect("bad pin produced source retirement vote");
        assert_eq!(
            DirectFailure::classify(&error),
            DirectFailure::AuthenticationRejected
        );
        assert!(b.is_err(), "bad pin produced target retirement vote");
        assert!(!t.root.path().join("work-b/host.db").exists());
        assert!(!t.root.path().join("work-b/output.bin").exists());
        return;
    }
    let (mut a, mut b) = (a.unwrap(), b.unwrap());
    let deadline = a.deadline().min(b.deadline());
    let target_file = t.root.path().join("work-b/output.bin");
    let db = t.root.path().join("work-b/host.db");
    let decisions = tokio::time::timeout_at(deadline, async {
        let ra = URL_SAFE_NO_PAD.encode(a.take_outbound().unwrap());
        let rb = URL_SAFE_NO_PAD.encode(b.take_outbound().unwrap());
        let got = phase(&mut wa, &mut wb, id, "retirement", A, json!({"payload":ra})).await;
        assert_eq!(got, ra);
        a.report_written().unwrap();
        b.receive(&URL_SAFE_NO_PAD.decode(got).unwrap()).unwrap();
        if matches!(case, Case::DuplicateRetirement) {
            put(&mut wa,json!({"type":"fleetSetup","request":{"stage":"retirement","id":id,"payload":ra}})).await;
            expect_closed(&mut wa).await;
            return None;
        }
        let got = phase(&mut wb, &mut wa, id, "retirement", B, json!({"payload":rb})).await;
        assert_eq!(got, rb);
        b.report_written().unwrap();
        a.receive(&URL_SAFE_NO_PAD.decode(got).unwrap()).unwrap();
        let (mut a, mut b) = (a.begin_relay_decision().unwrap(), b.begin_relay_decision().unwrap());
        let mut sa = a.take_outbound().unwrap();
        if matches!(case, Case::ConflictingAcceptance) {
            sa[3] ^= 1;
            put(&mut wa,json!({"type":"fleetSetup","request":{"stage":"acceptance","id":id,"payload":URL_SAFE_NO_PAD.encode(sa)}})).await;
            expect_closed(&mut wa).await;
            return None;
        }
        let sa = URL_SAFE_NO_PAD.encode(sa);
        let got = phase(&mut wa,&mut wb,id,"acceptance",A,json!({"payload":sa})).await;
        assert_eq!(got, sa);
        a.report_written().unwrap();
        b.receive(&URL_SAFE_NO_PAD.decode(got).unwrap()).unwrap();
        let sb = URL_SAFE_NO_PAD.encode(b.take_outbound().unwrap());
        let got = phase(&mut wb,&mut wa,id,"acceptance",B,json!({"payload":sb})).await;
        assert_eq!(got, sb);
        b.report_written().unwrap();
        if !matches!(case, Case::LostAcceptance) {
            a.receive(&URL_SAFE_NO_PAD.decode(got).unwrap()).unwrap();
        }
        Some((a,b))
    }).await.unwrap();
    let Some((a, b)) = decisions else {
        assert!(matches!(
            case,
            Case::DuplicateRetirement | Case::ConflictingAcceptance
        ));
        assert!(
            timeout(Duration::from_millis(60), get(&mut wb))
                .await
                .is_err()
        );
        assert!(!db.exists() && !target_file.exists());
        return;
    };
    if matches!(case, Case::LostAcceptance) {
        assert!(
            a.present_fallback()
                .err()
                .unwrap()
                .to_string()
                .contains("not verified")
        );
        let (request, _b) = b.present_fallback().unwrap();
        put(&mut wb, request).await;
        assert!(
            timeout(Duration::from_millis(60), get(&mut wb))
                .await
                .is_err()
        );
        assert!(!db.exists() && !target_file.exists());
        return;
    }
    let (ra, a) = a.present_fallback().unwrap();
    let (rb, b) = b.present_fallback().unwrap();
    assert_eq!(ra["fallbackDecision"], rb["fallbackDecision"]);
    let (ta, tb) = tokio::time::timeout_at(deadline, async {
        put(&mut wa, ra.clone()).await;
        put(&mut wb, rb).await;
        tokio::join!(get(&mut wa), get(&mut wb))
    })
    .await
    .unwrap();
    assert_eq!(ta["fallbackDecision"], ra["fallbackDecision"]);
    assert_eq!(tb["fallbackDecision"], ra["fallbackDecision"]);
    if matches!(case, Case::WrongTicket) {
        let mut wrong = tb;
        let value = wrong["fallbackDecision"][0].as_u64().unwrap() ^ 1;
        wrong["fallbackDecision"][0] = json!(value);
        assert!(
            b.accept(wrong.to_string().as_bytes())
                .err()
                .unwrap()
                .to_string()
                .contains("decision mismatch")
        );
        drop(a);
        assert!(!db.exists() && !target_file.exists());
        return;
    }
    let a = a.accept(ta.to_string().as_bytes()).unwrap();
    let b = b.accept(tb.to_string().as_bytes()).unwrap();
    let net = Network::direct();
    let ta = token(A);
    let tb = token(B);
    let (a, b) = tokio::join!(
        Box::pin(a.connect(&net, &ta)),
        Box::pin(b.connect(&net, &tb))
    );
    let ((a, la), (b, lb)) = (a.unwrap(), b.unwrap());
    assert!(!db.exists() && !target_file.exists());
    drop(new_private(&db).unwrap());
    let (_ka, sa) = tokio::sync::watch::channel(false);
    let (_kb, sb) = tokio::sync::watch::channel(false);
    let replay = matches!(case, Case::ReplayAfterData);
    let guard = replay
        .then(|| crate::fleet::relay_io::test_data_gate::hold(t.proposal.job().digest().unwrap()));
    let (source, target, ()) = tokio::join!(
        Box::pin(drive_leased_transfer(
            t.ra.clone(),
            a,
            la,
            TransferPlanSnapshot::test_fresh(Direction::SourceToTarget, None),
            sa
        )),
        Box::pin(drive_leased_transfer(
            t.rb.clone(),
            b,
            lb,
            TransferPlanSnapshot::test_fresh(Direction::TargetToSource, Some(db.clone())),
            sb
        )),
        async {
            if let Some((_guard, hit, release)) = guard {
                let bytes = tokio::time::timeout_at(deadline, hit)
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(bytes, 3);
                put(&mut wa, ra).await;
                let msg = tokio::time::timeout_at(deadline, get(&mut wa))
                    .await
                    .unwrap();
                assert_eq!(msg["code"], "FLEET_DATA_REJECTED");
                assert!(msg.get("ticket").is_none());
                release.send(()).unwrap();
            }
        }
    );
    if replay {
        assert!(source.is_err() && target.is_err());
        assert!(!target_file.exists());
        let host =
            t.rb.open_fleet_host(&db, InventoryLimits::default())
                .unwrap();
        let row = host
            .get(&JobKey::from_job(t.proposal.job()))
            .unwrap()
            .unwrap();
        assert_eq!(row.received(), 3);
        assert!(row.receipt().is_none() && row.intent().is_none());
        assert_eq!(host.inventory().unwrap().recorded_usage(), (3, 1));
        host.close().unwrap();
        return;
    }
    let TransferOutcome::SourceObserved(src) = source.unwrap() else {
        panic!("source did not observe")
    };
    let TransferOutcome::TargetSettled(dst) = target.unwrap() else {
        panic!("target did not settle")
    };
    assert_eq!(src.receipt(), &dst);
    assert_eq!(std::fs::read(target_file).unwrap(), b"abc");
    let host =
        t.rb.open_fleet_host(&db, InventoryLimits::default())
            .unwrap();
    let row = host
        .get(&JobKey::from_job(t.proposal.job()))
        .unwrap()
        .unwrap();
    assert_eq!(row.receipt(), Some(&dst));
    assert_eq!(host.inventory().unwrap().recorded_usage(), (0, 0));
    host.close().unwrap();
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn joint_fallback_runs_existing_data_pumps() {
    Box::pin(transfer(Case::Complete)).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn joint_fallback_wrong_ticket_digest_refuses_before_files() {
    Box::pin(transfer(Case::WrongTicket)).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn joint_fallback_lost_acceptance_does_not_open_files_or_issue_ticket() {
    Box::pin(transfer(Case::LostAcceptance)).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn joint_fallback_rejected_pin_never_produces_a_vote() {
    Box::pin(transfer(Case::BadPin)).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn joint_fallback_replay_after_first_data_retains_debt_and_never_mints_again() {
    Box::pin(transfer(Case::ReplayAfterData)).await;
}

async fn expect_closed(ws: &mut Control) {
    loop {
        match ws.next().await {
            None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
            Some(Ok(Message::Ping(p))) => {
                let _ = ws.send(Message::Pong(p)).await;
            }
            Some(Ok(Message::Pong(_))) => (),
            Some(Ok(Message::Text(raw))) => {
                let frame: Value = serde_json::from_str(&raw).unwrap();
                assert_eq!(frame["type"], "ping");
                put(ws, json!({"type":"pong","ts":frame["ts"]})).await;
            }
            _ => panic!("unexpected frame before fallback rejection"),
        }
    }
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn joint_fallback_relay_rejects_wrong_decision_before_forwarding() {
    Box::pin(transfer(Case::ConflictingAcceptance)).await;
}

#[tokio::test]
#[ignore = "OpenSSL fixture certificates"]
async fn joint_fallback_relay_rejects_duplicate_retirement() {
    Box::pin(transfer(Case::DuplicateRetirement)).await;
}
