use super::{live_candidate::pair, *};
#[cfg(any(windows, target_os = "linux"))]
#[path = "fallback_transfer_tests.rs"]
mod fallback_transfer_tests;
use crate::{
    fleet::{
        candidate::DirectClaim,
        candidate_exchange::CandidateExchange,
        quic_probe::tests::{fixture, trust},
        retirement_vote::{RETIREMENT_BYTES, RetirementExchange},
        route_strategy::{RoutePlan, RoutePreference},
        stun::ObservedDirectSocket,
    },
    network::Network,
};
use futures_util::{SinkExt, StreamExt};
use std::net::SocketAddr;
use tokio::{
    net::{TcpListener, TcpStream, UdpSocket},
    time::{Instant, timeout},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::WebSocketConfig},
};

fn route() -> RoutePlan {
    RoutePlan::new(
        &Network::direct(),
        RoutePreference::Auto,
        Duration::from_secs(10),
    )
    .unwrap()
}

async fn observe(
    plan: &RoutePlan,
    srv: &UdpSocket,
    mapping: Option<SocketAddr>,
) -> ObservedDirectSocket {
    let addr = srv.local_addr().unwrap();
    let (result, ()) = timeout(Duration::from_secs(2), async {
        tokio::join!(
            ObservedDirectSocket::observe(plan, "127.0.0.1:0".parse().unwrap(), addr),
            async {
                let mut req = [0; 64];
                let (n, from) = srv.recv_from(&mut req).await.unwrap();
                assert_eq!(n, 20);
                assert_eq!(&req[..8], &[0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42]);
                let SocketAddr::V4(mapped) = mapping.unwrap_or(from) else {
                    panic!("IPv4 fixture")
                };
                let mut reply = [0u8; 32];
                reply[..20].copy_from_slice(&req[..20]);
                reply[..4].copy_from_slice(&[1, 1, 0, 12]);
                reply[20..26].copy_from_slice(&[0, 1, 0, 8, 0, 1]);
                reply[26..28].copy_from_slice(&mapped.port().to_be_bytes());
                reply[28..].copy_from_slice(&mapped.ip().octets());
                assert_eq!(srv.send_to(&reply, from).await.unwrap(), reply.len());
            }
        )
    })
    .await
    .unwrap();
    result.unwrap()
}

async fn candidates(
    t: &Two,
    a: &RoutePlan,
    b: &RoutePlan,
    round: Uuid,
    drop_sink: Option<SocketAddr>,
) -> (
    CandidateExchange,
    CandidateExchange,
    ObservedDirectSocket,
    ObservedDirectSocket,
) {
    let srv = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (la, lb) = pair(t);
    let oa = observe(a, &srv, None).await;
    let ob = observe(b, &srv, drop_sink).await;
    let claim = |(srv, addr)| DirectClaim::new(srv, addr, 100, 50_000).unwrap();
    let mut ca =
        CandidateExchange::start_observed(la, a, round, claim(ob.observation()), &oa).unwrap();
    let mut cb =
        CandidateExchange::start_observed(lb, b, round, claim(oa.observation()), &ob).unwrap();
    let (ma, mb) = (ca.take_outbound().unwrap(), cb.take_outbound().unwrap());
    ca.report_written().unwrap();
    cb.report_written().unwrap();
    ca.receive(&mb).unwrap();
    cb.receive(&ma).unwrap();
    (ca, cb, oa, ob)
}

#[tokio::test]
async fn equal_mapping_from_a_different_socket_cannot_start_retirement() {
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let a = route();
    let srv = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (la, lb) = pair(&t);
    let oa = observe(&a, &srv, None).await;
    let substitute = observe(&a, &srv, Some(oa.observation().1)).await;
    assert_eq!(oa.observation(), substitute.observation());
    assert_ne!(oa.local_addr(), substitute.local_addr());
    let round = Uuid::new_v4();
    let peer = "127.0.0.1:43112".parse().unwrap();
    let claim = |addr| DirectClaim::new(srv.local_addr().unwrap(), addr, 100, 50_000).unwrap();
    let mut ca = CandidateExchange::start_observed(la, &a, round, claim(peer), &oa).unwrap();
    let mut cb = CandidateExchange::start(
        lb,
        &a,
        round,
        claim(oa.observation().1),
        (srv.local_addr().unwrap(), peer),
    )
    .unwrap();
    let ma = ca.take_outbound().unwrap();
    let mb = cb.take_outbound().unwrap();
    ca.report_written().unwrap();
    cb.report_written().unwrap();
    ca.receive(&mb).unwrap();
    cb.receive(&ma).unwrap();
    let addresses = a
        .approve_direct_addresses(substitute.local_addr(), peer)
        .unwrap();
    let error = ca
        .finish_retirement_setup(&a, addresses, &substitute)
        .err()
        .expect("substituted socket accepted");
    assert!(error.to_string().contains("changed observed socket"));
}

async fn retired_pair(
    t: &Two,
    tls: &std::path::Path,
    round: Uuid,
) -> (RetirementExchange, RetirementExchange) {
    // The fixture advertises a mapped target tuple that consumes the client's
    // UDP Initial without forwarding it to the actual listener.
    let sink = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = sink.local_addr().unwrap();
    let a = route();
    let b = route();
    let (ca, cb, oa, ob) = candidates(t, &a, &b, round, Some(port)).await;
    let source = oa.local_addr();
    let pa = a.approve_direct_addresses(source, port).unwrap();
    let pb = b.approve_direct_addresses(ob.local_addr(), source).unwrap();
    let end = (a.deadline(), b.deadline());
    let (a, b, ()) = tokio::join!(
        Box::pin(RetirementExchange::probe(
            ca,
            a,
            pa,
            oa,
            "localhost",
            trust(tls, "client", "server")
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
            let mut datagram = [0u8; 1500];
            let (n, from) = timeout(Duration::from_secs(2), sink.recv_from(&mut datagram))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(from, source);
            assert!(n >= 1200);
        }
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!((a.deadline(), b.deadline()), end);
    (a, b)
}

async fn websocket_pair() -> (WebSocketStream<TcpStream>, WebSocketStream<TcpStream>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let cfg = WebSocketConfig::default()
        .max_message_size(Some(RETIREMENT_BYTES))
        .max_frame_size(Some(RETIREMENT_BYTES));
    tokio::join!(
        async {
            let t = TcpStream::connect(addr).await.unwrap();
            tokio_tungstenite::client_async_with_config(format!("ws://{addr}"), t, Some(cfg))
                .await
                .unwrap()
                .0
        },
        async {
            let (t, _) = l.accept().await.unwrap();
            tokio_tungstenite::accept_async_with_config(t, Some(cfg))
                .await
                .unwrap()
        }
    )
}

async fn exchange_messages(
    a: &mut RetirementExchange,
    b: &mut RetirementExchange,
    drop_to_a: bool,
) -> [[u8; RETIREMENT_BYTES]; 2] {
    let (mut wa, mut wb) = websocket_pair().await;
    let sent = [a.take_outbound().unwrap(), b.take_outbound().unwrap()];
    wa.send(Message::binary(sent[0].to_vec())).await.unwrap();
    a.report_written().unwrap();
    wb.send(Message::binary(sent[1].to_vec())).await.unwrap();
    b.report_written().unwrap();
    let Message::Binary(ma) = wb.next().await.unwrap().unwrap() else {
        panic!("wrong frame type")
    };
    b.receive(&ma).unwrap();
    if !drop_to_a {
        let Message::Binary(mb) = wa.next().await.unwrap().unwrap() else {
            panic!("wrong frame type")
        };
        a.receive(&mb).unwrap();
    }
    sent
}

#[tokio::test]
#[ignore = "OpenSSL for actual STUN and QUIC retirement control"]
async fn real_retirement_votes_bind_both_roles_over_websocket() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b) = Box::pin(retired_pair(&t, tls.path(), Uuid::new_v4())).await;
    let until = a.deadline().min(b.deadline());
    let sent = tokio::time::timeout_at(until, exchange_messages(&mut a, &mut b, false))
        .await
        .unwrap();
    assert_eq!(a.finish().unwrap(), b.finish().unwrap());
    let source = t.a.load_identity().unwrap().public();
    let target = t.b.load_identity().unwrap().public();
    println!(
        "\nRETIREMENT-ORACLE {}",
        serde_json::json!({
            "warning":"PUBLIC cfg(test) fixture identities",
            "sourceKey":source, "targetKey":target,
            "sourceWire":sent[0].as_slice(), "targetWire":sent[1].as_slice(),
        })
    );
    assert!(!t.root.path().join("work-b/output.bin").exists());
}

#[tokio::test]
#[ignore = "OpenSSL for actual STUN and QUIC retirement control"]
async fn lost_retirement_vote_cannot_be_reported_as_shared_consumption() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b) = Box::pin(retired_pair(&t, tls.path(), Uuid::new_v4())).await;
    let until = a.deadline().min(b.deadline());
    tokio::time::timeout_at(until, exchange_messages(&mut a, &mut b, true))
        .await
        .unwrap();
    assert!(a.finish().unwrap_err().to_string().contains("not verified"));
    assert!(
        b.finish().is_ok(),
        "local observation does not mean peer accepted"
    );
    assert!(!t.root.path().join("work-b/output.bin").exists());
}

#[tokio::test]
#[ignore = "OpenSSL for actual STUN and QUIC retirement control"]
async fn fresh_setup_transcript_rejects_old_vote_even_with_same_round_and_grant() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let id = Uuid::new_v4();
    let ((mut a, _), (_, mut b)) = tokio::join!(
        Box::pin(retired_pair(&t, tls.path(), id)),
        Box::pin(retired_pair(&t, tls.path(), id))
    );
    let wire = a.take_outbound().unwrap();
    let current = b.take_outbound().unwrap();
    assert_eq!(&wire[3..51], &current[3..51]);
    assert_ne!(&wire[51..83], &current[51..83]);
    assert!(
        b.receive(&wire)
            .unwrap_err()
            .to_string()
            .contains("binding")
    );
    assert!(
        b.report_written()
            .unwrap_err()
            .to_string()
            .contains("closed")
    );
}

#[tokio::test]
#[ignore = "OpenSSL for actual STUN and QUIC retirement control"]
async fn damaged_signature_closes_exchange_without_a_choice() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b) = Box::pin(retired_pair(&t, tls.path(), Uuid::new_v4())).await;
    let wire = a.take_outbound().unwrap();
    let mut changed = wire;
    changed[RETIREMENT_BYTES - 1] ^= 1;
    assert!(
        b.receive(&changed)
            .unwrap_err()
            .to_string()
            .contains("signature invalid")
    );
    assert!(b.receive(&wire).unwrap_err().to_string().contains("closed"));
}

#[tokio::test]
#[ignore = "OpenSSL for actual STUN and QUIC retirement control"]
async fn altered_role_and_expired_original_deadline_fail_closed() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b) = Box::pin(retired_pair(&t, tls.path(), Uuid::new_v4())).await;
    let mut source = a.take_outbound().unwrap();
    source[1] = Direction::TargetToSource as u8;
    assert!(b.receive(&source).unwrap_err().to_string().contains("role"));
    assert!(
        b.take_outbound()
            .unwrap_err()
            .to_string()
            .contains("closed")
    );
    let deadline = a.deadline();
    tokio::time::sleep_until(deadline).await;
    assert!(Instant::now() >= deadline);
    assert!(
        a.report_written()
            .unwrap_err()
            .to_string()
            .contains("deadline expired")
    );
    assert!(a.finish().unwrap_err().to_string().contains("closed"));
}

#[tokio::test]
#[ignore = "OpenSSL for actual STUN probe material"]
async fn foreign_plan_and_changed_peer_are_refused_before_probe() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let a = route();
    let b = route();
    let (ca, cb, oa, ob) = candidates(&t, &a, &b, Uuid::new_v4(), None).await;
    let foreign = route();
    let wrong_plan = foreign
        .approve_direct_addresses(oa.local_addr(), ob.local_addr())
        .unwrap();
    let changed_peer = b
        .approve_direct_addresses(ob.local_addr(), oa.observation().0)
        .unwrap();
    let (a, b) = tokio::join!(
        Box::pin(RetirementExchange::probe(
            ca,
            foreign,
            wrong_plan,
            oa,
            "localhost",
            trust(tls.path(), "client", "server")
        )),
        Box::pin(RetirementExchange::probe(
            cb,
            b,
            changed_peer,
            ob,
            "localhost",
            trust(tls.path(), "server", "client")
        ))
    );
    assert!(a.err().unwrap().to_string().contains("changed route plan"));
    assert!(
        b.err()
            .unwrap()
            .to_string()
            .contains("changed candidate endpoints")
    );
}

use crate::fleet::retirement_vote::relay_decision::{ACCEPTANCE_BYTES, RelayDecisionExchange};

async fn decision_pair(
    t: &Two,
    tls: &std::path::Path,
    round: Uuid,
) -> (
    RelayDecisionExchange,
    RelayDecisionExchange,
    [[u8; RETIREMENT_BYTES]; 2],
) {
    let (mut a, mut b) = Box::pin(retired_pair(t, tls, round)).await;
    let end = (a.deadline(), b.deadline());
    let votes = tokio::time::timeout_at(end.0.min(end.1), exchange_messages(&mut a, &mut b, false))
        .await
        .unwrap();
    let (a, b) = (
        a.begin_relay_decision().unwrap(),
        b.begin_relay_decision().unwrap(),
    );
    assert_eq!((a.deadline(), b.deadline()), end);
    (a, b, votes)
}

async fn send_accept(
    x: &mut RelayDecisionExchange,
    socket: &mut WebSocketStream<TcpStream>,
) -> [u8; ACCEPTANCE_BYTES] {
    let wire = x.take_outbound().unwrap();
    socket.send(Message::binary(wire.to_vec())).await.unwrap();
    x.report_written().unwrap();
    wire
}

async fn get_accept(
    socket: &mut WebSocketStream<TcpStream>,
) -> tokio_tungstenite::tungstenite::Bytes {
    let Message::Binary(wire) = socket.next().await.unwrap().unwrap() else {
        panic!("expected acceptance bytes")
    };
    wire
}

#[tokio::test]
#[ignore = "OpenSSL for observed QUIC retirement and real WebSocket decision"]
async fn decision_same_immutable_digest_on_both_runtime_owners() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b, votes) = Box::pin(decision_pair(&t, tls.path(), Uuid::new_v4())).await;
    let until = a.deadline().min(b.deadline());
    let sent = tokio::time::timeout_at(until, async {
        let (mut wa, mut wb) = websocket_pair().await;
        let sa = send_accept(&mut a, &mut wa).await;
        b.receive(&get_accept(&mut wb).await).unwrap();
        let sb = send_accept(&mut b, &mut wb).await;
        a.receive(&get_accept(&mut wa).await).unwrap();
        [sa, sb]
    })
    .await
    .unwrap();
    let a = a.finish().unwrap();
    let b = b.finish().unwrap();
    assert_eq!(a.digest(), b.digest());
    assert_eq!(
        (a.role(), b.role()),
        (Direction::SourceToTarget, Direction::TargetToSource)
    );
    println!(
        "\nRELAY-DECISION-ORACLE {}",
        serde_json::json!({
            "warning":"PUBLIC cfg(test) fixture identities",
            "sourceKey":t.a.load_identity().unwrap().public(), "targetKey":t.b.load_identity().unwrap().public(),
            "sourceRetirement":votes[0].as_slice(), "targetRetirement":votes[1].as_slice(),
            "sourceAcceptance":sent[0].as_slice(), "targetAcceptance":sent[1].as_slice(), "digest":a.digest()
        })
    );
    assert!(!t.root.path().join("work-b/output.bin").exists());
}

#[tokio::test]
#[ignore = "OpenSSL for observed QUIC retirement and real WebSocket decision"]
async fn decision_disconnect_after_acceptance_write_never_proves_peer_completion() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b, _) = Box::pin(decision_pair(&t, tls.path(), Uuid::new_v4())).await;
    let until = a.deadline().min(b.deadline());
    tokio::time::timeout_at(until, async {
        let (mut wa, mut wb) = websocket_pair().await;
        send_accept(&mut a, &mut wa).await;
        b.receive(&get_accept(&mut wb).await).unwrap();
        send_accept(&mut b, &mut wb).await;
        // The source's transport is dropped after the target's local write;
        // the target cannot distinguish this from successful delivery.
        drop(wa);
        drop(wb);
    })
    .await
    .unwrap();
    assert!(a.finish().unwrap_err().to_string().contains("not verified"));
    assert_eq!(b.finish().unwrap().role(), Direction::TargetToSource);
    assert!(!t.root.path().join("work-b/output.bin").exists());
}

#[tokio::test]
#[ignore = "OpenSSL for observed QUIC retirement"]
async fn decision_cannot_start_without_both_retirement_observations() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b) = Box::pin(retired_pair(&t, tls.path(), Uuid::new_v4())).await;
    let b_wire = b.take_outbound().unwrap();
    b.report_written().unwrap();
    let _ = a.take_outbound().unwrap();
    a.receive(&b_wire).unwrap();
    assert!(
        a.begin_relay_decision()
            .err()
            .unwrap()
            .to_string()
            .contains("write not reported")
    );
    assert!(
        b.begin_relay_decision()
            .err()
            .unwrap()
            .to_string()
            .contains("peer retirement vote not verified")
    );
}

#[tokio::test]
#[ignore = "OpenSSL for observed QUIC retirement and real WebSocket decision"]
async fn decision_foreign_signed_digest_and_duplicate_fail_closed() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let id = Uuid::new_v4();
    let ((mut a, mut b, _), (mut foreign, _, _)) = tokio::join!(
        Box::pin(decision_pair(&t, tls.path(), id)),
        Box::pin(decision_pair(&t, tls.path(), id))
    );
    let until = a.deadline().min(b.deadline()).min(foreign.deadline());
    tokio::time::timeout_at(until, async {
        let (mut wa, mut wb) = websocket_pair().await;
        let wrong = send_accept(&mut foreign, &mut wa).await;
        assert!(
            b.receive(&get_accept(&mut wb).await)
                .unwrap_err()
                .to_string()
                .contains("digest mismatch")
        );
        let own = a.take_outbound().unwrap();
        assert_ne!(&own[3..35], &wrong[3..35]);
        assert!(
            b.take_outbound()
                .unwrap_err()
                .to_string()
                .contains("closed")
        );
    })
    .await
    .unwrap();
    let (mut a, mut b, _) = Box::pin(decision_pair(&t, tls.path(), Uuid::new_v4())).await;
    let sent = a.take_outbound().unwrap();
    b.receive(&sent).unwrap();
    assert!(
        b.receive(&sent)
            .unwrap_err()
            .to_string()
            .contains("duplicate")
    );
    assert!(b.finish().unwrap_err().to_string().contains("closed"));
}

#[tokio::test]
#[ignore = "OpenSSL for observed QUIC retirement and real WebSocket decision"]
async fn decision_delayed_valid_acceptance_is_rejected_at_original_cutoff() {
    let tls = tempfile::tempdir().unwrap();
    fixture(tls.path());
    let t = two_with_route(RoutePolicy::DirectPreferred);
    let (mut a, mut b, _) = Box::pin(decision_pair(&t, tls.path(), Uuid::new_v4())).await;
    let until = a.deadline();
    let (mut wa, mut wb) = tokio::time::timeout_at(until.min(b.deadline()), websocket_pair())
        .await
        .unwrap();
    tokio::time::timeout_at(until.min(b.deadline()), send_accept(&mut b, &mut wb))
        .await
        .unwrap();
    let wire = tokio::time::timeout_at(until, get_accept(&mut wa))
        .await
        .unwrap();
    tokio::time::sleep_until(until).await;
    assert!(
        a.receive(&wire)
            .unwrap_err()
            .to_string()
            .contains("deadline expired")
    );
    assert!(a.finish().unwrap_err().to_string().contains("closed"));
    assert!(!t.root.path().join("work-b/output.bin").exists());
}
